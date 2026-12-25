#!/bin/sh
# Drives Preferences, Startup, Installed and search with real keys and the pointer, and
# checks what each wrote. Needs xdotool, which the dev images lack, so add it to the
# throwaway container:
#     scripts/dev.sh ubuntu sh -c 'apt-get update -qq && apt-get install -yqq xdotool >/dev/null &&
#         crates/perch/tests/preferences.sh'
# On fedora, `dnf install -yq xdotool` instead.
# Its own X server, session bus and XDG directories, so it can run beside the other suites.
set -eu
cd "$(dirname "$0")/../../.."

if [ "${1:-}" != --inside ]; then
    command -v xdotool >/dev/null || { echo "xdotool is not installed"; exit 2; }
    cargo build -q -p perch -p perchd
    root=$(mktemp -d)
    trap 'rm -rf "$root"' EXIT
    mkdir -m 700 "$root/run"
    env HOME="$root/home" XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/config" \
        XDG_DATA_HOME="$root/data" XDG_STATE_HOME="$root/state" XDG_CACHE_HOME="$root/cache" \
        XDG_CONFIG_DIRS="$root/etc" XDG_DATA_DIRS="$root/share:/usr/local/share:/usr/share" \
        XDG_CURRENT_DESKTOP=GNOME GSETTINGS_BACKEND=memory GDK_BACKEND=x11 NO_AT_BRIDGE=1 \
        GTK_A11Y=none ADW_DEBUG_COLOR_SCHEME=prefer-dark \
        xvfb-run -a -s '-screen 0 1280x900x24' \
        dbus-run-session -- sh crates/perch/tests/preferences.sh --inside "$root"
    exit
fi

root=$2
bin=${CARGO_TARGET_DIR:-target}/debug
out=dist/shots/$(. /etc/os-release && echo "$ID")
log=$root/app.log
mkdir -p "$out" "$root/etc/autostart" "$root/share/applications" "$XDG_CONFIG_HOME/gtk-4.0"
printf '[Settings]\ngtk-decoration-layout=appmenu:close\n' >"$XDG_CONFIG_HOME/gtk-4.0/settings.ini"
failures=0
# Where things are at 1280x900, read off the screenshots: the first item's drag handle, the
# first entry's switch, "Add an app" and the filter of Installed.
DRAG_X=230 DRAG_Y=253
SWITCH_X=1202 SWITCH_Y=234
ADD_X=1170 ADD_Y=100
FILTER_X=1129 FILTER_Y=100

# One system autostart entry, and one application that says when it was opened.
printf '[Desktop Entry]\nType=Application\nName=Backup Agent\nComment=Keeps copies\nExec=true\n' \
    >"$root/etc/autostart/backup.desktop"
printf '[Desktop Entry]\nType=Application\nName=Zz Demo\nExec=touch %s/opened\n' "$root" \
    >"$root/share/applications/zz-demo.desktop"

"$bin/perchd" --mock >"$root/daemon.log" 2>&1 &
daemon_pid=$!
app_pid=
trap 'for p in $app_pid $daemon_pid; do kill "$p" 2>/dev/null || :; done' EXIT
gdbus wait --session --timeout 10 org.perch.Monitor1
"$bin/perch" >"$log" 2>&1 &
app_pid=$!
gdbus wait --session --timeout 10 org.perch.Perch
sleep 2

# check WHAT CONDITION: waits a moment for a slow machine to catch up.
check() {
    tries=0
    until eval "$2"; do
        tries=$((tries + 1))
        if [ "$tries" -ge 15 ]; then
            echo "FAIL: $1"
            failures=$((failures + 1))
            return 0
        fi
        sleep 0.2
    done
    echo "ok: $1"
}
get() {
    gdbus call --session --dest org.perch.Monitor1 --object-path /org/perch/Monitor1 \
        --method "org.perch.Monitor1.$1" | sed "s/^('//; s/',)\$//"
}
config() { get GetConfig | grep -q -- "$1"; }
awake() { get GetTotals | grep -q -- "$1"; }
# The bar items in their order, as "cpu ram swap ...".
order() {
    get GetConfig | sed 's/.*"items":\[//; s/\].*//' |
        grep -o '"kind":"[a-z]*"' | cut -d'"' -f4 | tr '\n' ' '
}
# act NAME [TARGET]: one of the window's actions.
act() {
    gdbus call --session --dest org.perch.Perch --object-path /org/perch/Perch/window/1 \
        --method org.gtk.Actions.Activate "$1" "[${2:+<\"$2\">}]" '{}' >/dev/null
    sleep 0.8
}
# The last thing the window says about itself: page and focus.
state() {
    act debug-state
    grep '^page=' "$log" | tail -n 1
}
key() {
    xdotool key "$@"
    sleep 0.3
}
type_in() {
    xdotool type --delay 40 "$1"
    sleep 0.6
}
click() {
    xdotool mousemove "$1" "$2" click 1
    sleep 0.6
    xdotool mousemove 1270 890
}
# Escape, and time for the dialog to go.
close() {
    key Escape
    sleep 0.6
}
shot() { import -window root "$out/preferences-$1.png"; }
# Presses Tab until the focus reads $1, or gives up.
tab_to() {
    i=0
    while [ $i -lt 30 ]; do
        state | grep -q -- "focus=$1" && return 0
        key Tab
        i=$((i + 1))
    done
    return 1
}
xdotool mousemove 1270 890

# --- Preferences ---
before=$(get GetConfig)
key ctrl+comma
sleep 1
shot bar
check "opening Preferences writes nothing" '[ "$(get GetConfig)" = "$before" ]'

key Tab
key space
check "Tab reaches the first Show switch and Space turns it off" \
    'config "\"kind\":\"cpu\",\"shown\":false"'
key space
check "Space turns it on again" 'config "\"kind\":\"cpu\",\"shown\":true"'
key alt+Down
check "Alt+Down moves the row" 'order | grep -q "^ram cpu "'
key alt+Up
check "Alt+Up moves it back" 'order | grep -q "^cpu ram "'

# Drag the first row by its handle onto the third. GTK starts a drag only from real motion.
xdotool mousemove "$DRAG_X" "$DRAG_Y"
sleep 0.2
xdotool mousedown 1
sleep 0.2
for y in 4 8 12 18 26 34 44 56 66 72 76; do
    xdotool mousemove "$((DRAG_X + 2))" "$((DRAG_Y + y))"
    sleep 0.08
done
sleep 0.4
xdotool mouseup 1
sleep 1
check "dragging a row reorders the bar" 'order | grep -q "^ram swap cpu "'
close

# --- Search, and the General section it leads to ---
key ctrl+k
sleep 0.5
type_in theme
key Return
sleep 1.5
shot general
key Tab
key Right
check "search opens General, where the arrows choose a theme" 'config "\"theme\":\"light\""'
for _ in 1 2 3 4 5 6; do key Tab; done
key Right
sleep 0.8
check "Keep awake starts from the keyboard" '! awake "\"awake\":null"'
key Left
sleep 0.8
check "and stops" 'awake "\"awake\":null"'
close

key ctrl+k
sleep 0.5
type_in "awake 1 hour"
key Return
sleep 0.8
check "search starts Keep awake" '! awake "\"awake\":null"'

# --- Startup ---
act page startup
override=$XDG_CONFIG_HOME/autostart/backup.desktop
check "the list is reached with Tab" 'tab_to GtkListBoxRow'
key Down
key Return
sleep 0.5
shot startup-off
check "Enter turns a system entry off in the user's directory" 'grep -q "^Hidden=true" "$override"'
check "and leaves the system file alone" '! grep -q Hidden "$root/etc/autostart/backup.desktop"'
key Return
sleep 0.5
check "Enter again removes the override" '[ ! -e "$override" ]'
click "$SWITCH_X" "$SWITCH_Y"
check "a click on the switch turns it off" 'grep -q "^Hidden=true" "$override"'
click "$SWITCH_X" "$SWITCH_Y"
check "and on again" '[ ! -e "$override" ]'

click "$ADD_X" "$ADD_Y"
type_in "zz demo"
key Return
sleep 0.8
check "Add an app copies it to the user's autostart" \
    '[ -f "$XDG_CONFIG_HOME/autostart/zz-demo.desktop" ]'

# --- Installed ---
act page installed
click "$FILTER_X" "$FILTER_Y"
type_in "zz demo"
shot installed
check "the list is reached from the filter" 'tab_to GtkListBoxRow'
key Return
sleep 1.5
check "Enter opens the app" '[ -f "$root/opened" ]'

key ctrl+k
sleep 0.5
type_in battery
key Return
check "search goes to a page" 'state | grep -q "^page=battery "'
key ctrl+k
sleep 0.5
close
check "Escape closes search and leaves the page" 'state | grep -q "^page=battery "'

check "the window printed no warnings from GTK" '! grep -E "(Gtk|Adw|GLib)-[A-Za-z]*-?(WARNING|CRITICAL)" "$log"'

if [ "$failures" -gt 0 ]; then
    echo "$failures checks failed; screenshots are in $out"
    exit 1
fi
echo "all checks passed"
