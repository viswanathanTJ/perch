#!/bin/sh
# Drives the window with real key presses and checks what it did.
# Needs xdotool, which the dev images lack, so add it to the throwaway container:
#     scripts/dev.sh ubuntu sh -c 'apt-get update -qq && apt-get install -yqq xdotool >/dev/null &&
#         crates/perch/tests/input.sh'
# Only examples/fake_daemon.rs is used; it never signals a process. The administrator
# helper is a stand-in script, so no password is ever asked for.
set -eu
cd "$(dirname "$0")/../../.."

if [ "${1:-}" != --inside ]; then
    command -v xdotool >/dev/null || { echo "xdotool is not installed"; exit 2; }
    cargo build -q -p perch --bins --examples
    cargo build -q -p perchd --bin perch-admin
    exec xvfb-run -a -s '-screen 0 1280x900x24' dbus-run-session -- sh crates/perch/tests/input.sh --inside
fi

bin=${CARGO_TARGET_DIR:-target}/debug
out=dist/shots/$(. /etc/os-release && echo "$ID")
mkdir -p "$out"
log=$(mktemp)
daemon_log=$(mktemp)
helper=$(mktemp -d)
# No renderer variables, so the app picks its own as it does for a user.
unset GSK_RENDERER GDK_DISABLE
export GDK_BACKEND=x11 NO_AT_BRIDGE=1 GTK_A11Y=none ADW_DEBUG_COLOR_SCHEME=prefer-dark
export XDG_CONFIG_HOME="$(mktemp -d)" XDG_STATE_HOME="$(mktemp -d)"
mkdir "$XDG_CONFIG_HOME/gtk-4.0"
printf '[Settings]\ngtk-decoration-layout=appmenu:close\n' >"$XDG_CONFIG_HOME/gtk-4.0/settings.ini"
# The first run refuses, as a closed password box does; later ones answer each line.
cat >"$helper/perch-admin" <<'STAND_IN'
#!/bin/sh
dir=$(dirname "$0")
echo run >>"$dir/runs"
[ "$(wc -l <"$dir/runs")" -gt 1 ] || { read -r _; exit 126; }
while read -r _; do
    echo ask >>"$dir/asks"
    echo '{"cpu_watts":12.5,"drives":[{"name":"nvme0n1","healthy":true,"worn_pct":3,"power_on_hours":2400,"written":9000000000000,"unsafe_shutdowns":4,"media_errors":0}],"processes":[]}'
done
echo eof >>"$dir/asks"
STAND_IN
chmod +x "$helper/perch-admin"
export PERCH_ADMIN_STAND_IN="$helper/perch-admin"
daemon_pid= app_pid= failures=0
trap 'for p in $app_pid $daemon_pid; do kill "$p" 2>/dev/null || :; done' EXIT

check() {
    if eval "$2"; then
        echo "ok: $1"
    else
        echo "FAIL: $1 ($(grep '^page=' "$log" | tail -n 1 | cut -c1-220))"
        failures=$((failures + 1))
    fi
}
# act NAME [VARIANT]
act() {
    gdbus call --session --dest org.perch.Perch --object-path /org/perch/Perch/window/1 \
        --method org.gtk.Actions.Activate "$1" "[${2:+<$2>}]" '{}' >/dev/null
    sleep 0.1
}
state() {
    sleep 0.1
    act debug-state
    grep '^page=' "$log" | tail -n 1
}
has() { state | grep -q -- "$1"; }
# One word of the state, such as `field focus`.
field() { state | sed "s/.* $1=\([^ ]*\).*/\1/"; }
key() {
    xdotool key "$@"
    sleep 0.25
}
# The function keys by their codes: Xvfb's keymap makes xdotool add Alt to their names.
F5=71 F9=75
type_in() {
    xdotool type --delay 40 "$1"
    sleep 0.8
}
sent() { grep -c "^$1 " "$daemon_log" || :; }
last() { grep "^$1 " "$daemon_log" | tail -n 1; }
# Presses Tab until the focus reads $1, or gives up.
tab_to() {
    i=0
    while [ $i -lt 60 ]; do
        field focus | grep -q -- "$1" && return 0
        key Tab
        i=$((i + 1))
    done
    return 1
}
# Ctrl+K, type, Enter.
search() {
    key ctrl+k
    sleep 0.6
    type_in "$1"
    key Return
    sleep 1
}
start() {
    "$bin/examples/fake_daemon" "$1" >"$daemon_log" &
    daemon_pid=$!
    gdbus wait --session --timeout 10 org.perch.Monitor1
    shift
    "$bin/perch" "$@" >>"$log" 2>&1 &
    app_pid=$!
    gdbus wait --session --timeout 10 org.perch.Perch
    sleep 3
    # Out of the way, so that no tooltip or hover takes part.
    xdotool mousemove 1279 899
}
finish() {
    kill "$app_pid" "$daemon_pid"
    wait "$app_pid" "$daemon_pid" 2>/dev/null || :
    app_pid= daemon_pid=
}
shot() { import -window root "$out/input-$1.png"; }

# --- Pages and the keys that move between them ---
start churn
check "it opens on Overview, on the sidebar" "has 'page=overview .*focus=sidebar:overview'"
n=0
for page in overview apps processes startup installed cpu memory gpu disk network temperature \
    battery; do
    case $n in
    9) keys=ctrl+0 ;;
    10) keys=ctrl+minus ;;
    11) keys=ctrl+equal ;;
    *) keys=ctrl+$((n + 1)) ;;
    esac
    key "$keys"
    check "$keys opens $page" "has 'page=$page '"
    n=$((n + 1))
done
key alt+3
check "Alt+3 opens Processes" "has 'page=processes '"
key ctrl+Tab
check "Ctrl+Tab goes to the next page" "has 'page=startup '"
key ctrl+shift+Tab
check "Ctrl+Shift+Tab goes back" "has 'page=processes '"
key ctrl+1
key Up
check "Up from the first page goes to the last" "has 'page=battery .*focus=sidebar:battery'"
key Down
check "and Down from the last to the first" "has 'page=overview .*focus=sidebar:overview'"
key Down
check "Down in the sidebar opens the next page" "has 'page=apps .*focus=sidebar:apps'"
key Tab
check "Tab leaves the sidebar for the header" "has 'page=apps .*focus=Search'"
check "and goes on into the page's rows" "tab_to '@[0-9]*:'"
key $F9
check "F9 narrows the sidebar" "has 'sidebar=compact'"
key $F9
check "F9 widens it again" "has 'sidebar=wide'"
key $F5
check "F5 leaves the window working" "has 'page=apps '"

# --- Apps: filter field, rows, Stop ---
key ctrl+f
check "Ctrl+F puts the keyboard in the filter field" "has 'focus=GtkText'"
type_in service-21
check "typing filters" "has 'rows=1 '"
key Down
check "Down goes from the field into the list" "has 'focus=.*@10210:'"
key Return
check "Enter opens the row" "has 'open=10210:'"
key Escape
check "Escape closes it" "has 'open=none .*focus=.*@10210:'"
key Delete
check "Delete arms Stop" "has 'armed=true'"
check "nothing is sent while only armed" "[ \$(sent Stop) = 0 ]"
sleep 3.2
check "the confirmation times out after 3 s" "has 'armed=false'"
xdotool keydown Delete
sleep 1.5
check "a held Delete does not confirm" "[ \$(sent Stop) = 0 ]"
xdotool keyup Delete
key Delete
sleep 0.6
check "after letting go, Delete again sends one Stop" "[ \$(sent Stop) = 1 ]"
check "it stops the whole app, and that app only" "last Stop | grep -q '\\[\"10210:11210\"'"
shot apps-stopped

key ctrl+1
key ctrl+2
key ctrl+f
key ctrl+a
key BackSpace
key Down
key Down
key Down
chosen=$(field focus)
sleep 7
check "the focus stays on the same app across refreshes" "[ \"\$(field focus)\" = '$chosen' ]"

# --- The columns of Apps, from the keyboard ---
writes=$(sent SetConfig)
check "the column button takes the keyboard" "key ctrl+1 && key ctrl+2 && tab_to '^Choose_columns'"
key Return
key Tab
key space
sleep 0.6
check "ticking a column saves it" "[ \$(sent SetConfig) -gt $writes ] && last SetConfig | grep -q 'hidden_columns'"
key Escape

# --- Processes ---
key alt+3
key ctrl+f
type_in conmon
check "the filter matches a wrapper's name" "has 'page=processes .* rows=[1-9]'"
key Down
check "Down goes into the list" "has 'focus=.*@[0-9]*:'"
row=$(field focus | sed 's/.*@//')
key Return
check "Enter opens a process's row" "has 'open=$row '"
shot processes-open
key Escape
check "Escape closes it" "has 'open=none '"
stops=$(sent Stop)
key Delete
check "Delete arms Stop for one process" "has 'armed=true'"
sleep 0.6
key Delete
sleep 0.6
check "and confirms after a pause" "[ \$(sent Stop) = $((stops + 1)) ]"
check "it sends that one process" "[ \"\$(last Stop)\" = 'Stop [\"$row\"]' ]"

# --- Overview: by app, rearranging, keep awake ---
key ctrl+1
writes=$(sent SetConfig)
check "a By app switch takes the keyboard" "tab_to '^By_app'"
key space
sleep 0.6
check "By app is saved" "[ \$(sent SetConfig) = $((writes + 1)) ] && last SetConfig | grep -q '\"by_app\":true'"
search 'compact mode'
check "Preferences offers Edit cards to the keyboard" "tab_to '^Edit_cards'"
key Return
sleep 1
check "it opens the Overview for editing, on the button that ends it" "has 'page=overview .*focus=Done'"
shot overview-editing
writes=$(sent SetConfig)
check "a card can be moved from the keyboard" "tab_to '^Move_.*_on'"
key Return
sleep 0.6
check "moving is saved" "[ \$(sent SetConfig) = $((writes + 1)) ]"
check "everything can be put back" "tab_to '^Put_everything_back'"
key Return
sleep 0.6
check "and that is saved" "[ \$(sent SetConfig) = $((writes + 2)) ]"
check "Done takes the keyboard" "tab_to '^Done'"
key Return
check "Done ends it and goes" "! has 'focus=Done'"

key ctrl+1
check "the Keep awake button takes the keyboard" "tab_to '^Keep_awake'"
key Return
sleep 1
check "it asks to stay awake for an hour, screen on" "last SetAwake | grep -q '\"minutes\":60' && last SetAwake | grep -q '\"screen\":true'"
key Return
sleep 1
check "pressing again lets the computer sleep" "last SetAwake | grep -q null"
# What Preferences' "Keep the screen on too" saves; every way of asking must follow it.
mkdir -p "$XDG_STATE_HOME/perch"
printf '[awake]\nscreen=false\n' >"$XDG_STATE_HOME/perch/window"
search 'keep awake: 30'
check "the search asks with the saved screen choice" "last SetAwake | grep -q '\"minutes\":30' && last SetAwake | grep -q '\"screen\":false'"
rm "$XDG_STATE_HOME/perch/window"

# --- What the search opens ---
# The fake replaces apps as it goes, so ask for one that is listed now.
key ctrl+2
check "a row is there to ask for" "tab_to '@[0-9]*:'"
key Down
key Down
pid=$(field focus | sed 's/.*@\([0-9]*\):.*/\1/')
name=$(printf 'service-%02d' $(((pid - 10000) / 10)))
key ctrl+1
search "$name"
check "the search opens an app in Apps" "has 'page=apps .*open=$pid:.*focus=.*@$pid:'"
key ctrl+1
search "$pid"
check "the search opens a process in Processes" "has 'page=processes .*open=$pid:.*focus=.*@$pid:'"
shot search-process

# --- Graphs ---
# Longer than the hardware goes unread on this page.
key ctrl+2
sleep 14
key ctrl+1
sleep 1
check "time on Apps leaves no gap in the GPU graph" "has ' gaps=0 '"
key ctrl+6
check "a graph takes the keyboard" "tab_to '^PerchCanvas'"
key Left
key Left
shot cpu-marker
check "arrows keep the keyboard on the graph" "has 'focus=PerchCanvas'"
# --- Unlocking perch-admin ---
key ctrl+1
search administrator
check "the search opens Preferences at Advanced" "tab_to '^Unlock'"
key Return
sleep 1.5
check "a refused password leaves Unlock offered" "[ \$(wc -l <\"\$helper/runs\") = 1 ] && tab_to '^Unlock'"
key Return
sleep 3
check "Unlock again starts the helper" "[ \$(wc -l <\"\$helper/runs\") = 2 ] && grep -q ask \"\$helper/asks\""
key Escape
key ctrl+9
sleep 2.5
shot disk-unlocked
check "the unlocked Disk page still fits" "has 'page=disk .*scrolls=false'"
key ctrl+6
sleep 1
shot cpu-unlocked
check "and the CPU page" "has 'page=cpu .*scrolls=false'"
check "the helper is asked again at each refresh" "[ \$(grep -c ask \"\$helper/asks\") -ge 3 ]"

key ctrl+q
sleep 1.5
check "Ctrl+Q ends the process" "! kill -0 $app_pid 2>/dev/null"
check "and the helper with it" "grep -q eof \"\$helper/asks\""
app_pid=
kill "$daemon_pid"
wait "$daemon_pid" 2>/dev/null || :
daemon_pid=

# --- The real helper, run without root, speaks the same lines ---
PERCH_ADMIN_STAND_IN="$bin/perch-admin"
start churn
search administrator
check "Unlock takes the keyboard" "tab_to '^Unlock'"
key Return
sleep 5
check "perch-admin answers and stays for the next question" "pgrep -P $app_pid -x perch-admin >/dev/null"
admin=$(pgrep -P "$app_pid" -x perch-admin || :)
finish
sleep 1
check "and it ends with the window" "[ -n '$admin' ] && ! kill -0 '$admin' 2>/dev/null"
PERCH_ADMIN_STAND_IN="$helper/perch-admin"

# --- What is asked for, and when ---
start churn
key ctrl+2
sleep 3
histories=$(sent GetHistory) hardwares=$(sent GetHardware)
sleep 8
check "a page without graphs asks for no history" "[ \$(sent GetHistory) = $histories ]"
check "and only rarely for hardware" "[ \$(sent GetHardware) -le $((hardwares + 1)) ]"
key ctrl+6
sleep 6
check "a page with graphs does not ask for it at every refresh" "[ \$(sent GetHistory) -le $((histories + 1)) ]"
histories=$(sent GetHistory)
act range "'hour'"
sleep 3
check "a new range asks for it once" "[ \$(sent GetHistory) = $((histories + 1)) ] && last GetHistory | grep -q hour"
finish

# --- A service from before GetHardware and GetHistory ---
start old
key ctrl+7
check "a resource page opens without details" "has 'page=memory '"
shot old-service
# Last: with no window manager, the keyboard does not come back from the second window.
key ctrl+question
sleep 1
shot shortcuts
check "Ctrl+? lists the shortcuts" "xdotool search --name '^Keyboard shortcuts$' >/dev/null"
finish

grep -E 'CRITICAL|WARNING|panicked' "$log" | sort | uniq -c | head || :
echo "$failures failure(s)"
[ "$failures" -eq 0 ]
