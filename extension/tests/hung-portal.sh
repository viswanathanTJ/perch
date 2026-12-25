#!/bin/sh
# Opens the window while the desktop portal accepts calls and never answers, as can happen
# right after login. GTK waits 25 s per question, so the window must not ask any, and must
# still follow the system's light or dark style and high contrast without it.
#   extension/tests/hung-portal.sh [path/to/perch]      private headless GNOME Shell, no real session
# The style is read through a debug action, so only a debug build is checked for it.
set -eu
perch=${1:-/usr/bin/perch}
root=$(mktemp -d "${TMPDIR:-/tmp}/perch-portal.XXXXXX")
mkdir -m 700 "$root/run"
mkdir -p "$root/home" "$root/data" "$root/config/glib-2.0/settings"
# A keyfile of the test's own, which `gsettings set` can change while the window watches.
cat > "$root/config/glib-2.0/settings/keyfile" <<K
[org/gnome/desktop/interface]
color-scheme='prefer-dark'
K
cat > "$root/inner.sh" <<'I'
gjs -c "const {Gio, GLib} = imports.gi;
Gio.bus_own_name(Gio.BusType.SESSION, 'org.freedesktop.portal.Desktop', 0, null,
    null, null);
new GLib.MainLoop(null, false).run();" & portal=$!
dbus-daemon --config-file="$XDG_RUNTIME_DIR/../system.conf" --nofork & system=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -S "$XDG_RUNTIME_DIR/system" ] && break; sleep 0.2; done
gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x900 --wayland-display perch-test > "$XDG_RUNTIME_DIR/shell.log" 2>&1 & shell=$!
# Frozen, not just busy: GDBus answers for unknown objects from its own thread.
gdbus wait --session --timeout 10 org.freedesktop.portal.Desktop
kill -STOP "$portal"
app=
trap 'kill $app $shell $system 2>/dev/null; kill -KILL $portal' EXIT
for _ in $(seq 40); do [ -S "$XDG_RUNTIME_DIR/perch-test" ] && break; sleep 0.5; done
[ -S "$XDG_RUNTIME_DIR/perch-test" ] || { tail -n 8 "$XDG_RUNTIME_DIR/shell.log"; echo "no display"; exit 2; }
fail=0
open_window() {
    "$perch" & app=$!
}
close_window() {
    act debug-close
    wait "$app" || fail=1
    app=
}
window() {
    gdbus call --session --dest org.perch.Perch --object-path /org/perch/Perch/window/1 \
        --method "org.gtk.Actions.$@" 2>/dev/null
}
act() {
    window Activate "$1" '[]' '{}' >/dev/null || fail=1
}
# expect TEXT WHAT: the window's style holds TEXT within 5 s.
expect() {
    for _ in $(seq 20); do
        case "$(window Describe debug-style)" in
        *"$1"*)
            echo "ok: $2 ($1)"
            return
            ;;
        esac
        sleep 0.25
    done
    echo "FAIL: $2: wanted $1, got $(window Describe debug-style)"
    fail=1
}
system() {
    gsettings set "org.gnome.desktop.$1" "$2" "$3"
}
# Perch's own setting, through the daemon as Preferences does it.
perch_theme() {
    gjs -c "const {Gio, GLib} = imports.gi;
const call = (method, args) => Gio.DBus.session.call_sync('org.perch.Monitor1',
    '/org/perch/Monitor1', 'org.perch.Monitor1', method, args, null, 0, -1, null);
const config = JSON.parse(call('GetConfig', null).deepUnpack()[0]);
config.theme = '$1';
call('SetConfig', new GLib.Variant('(s)', [JSON.stringify(config)]));"
}

export WAYLAND_DISPLAY=perch-test
perch=$1
start=$(date +%s%N)
open_window
# The window asks for the daemon once it is up.
if ! gdbus wait --session --timeout "${LIMIT:-40}" org.perch.Monitor1; then
    echo "window not ready after ${LIMIT:-40} s"
    exit 1
fi
ms=$((($(date +%s%N) - start) / 1000000))
echo "window ready after $ms ms"
[ "$ms" -lt 5000 ] || exit 1
sleep 1
if ! window List | grep -q debug-state; then
    echo "release build: light and dark not checked"
    exit 0
fi

expect dark=true "opens dark when the system prefers dark"
system interface color-scheme prefer-light
expect dark=false "follows the system to light while open"
system interface color-scheme prefer-dark
expect dark=true "and back to dark"
perch_theme light
expect dark=false "Light wins over a dark system"
system interface color-scheme prefer-light
perch_theme dark
expect dark=true "Dark wins over a light system"
perch_theme system
expect dark=false "Follow system goes back"
system a11y.interface high-contrast true
expect high-contrast=true "follows high contrast without the portal"
system a11y.interface high-contrast false
expect high-contrast=false "and back"
close_window

open_window
expect dark=false "opens light when the system prefers light"
close_window
exit $fail
I
mkdir -p "$root/data/dbus-1/services"
perchd=${PERCHD:-/usr/bin/perchd}
printf '[D-BUS Service]\nName=org.perch.Monitor1\nExec=%s --mock\n' "$perchd" > "$root/data/dbus-1/services/a.service"
cat > "$root/bus.conf" <<C
<busconfig><type>session</type><listen>unix:dir=$root/run</listen><servicedir>$root/data/dbus-1/services</servicedir>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
C
sed -e "s|<listen>.*</listen>|<listen>unix:path=$root/run/system</listen>|" -e 's|<servicedir>.*</servicedir>||' \
    "$root/bus.conf" > "$root/system.conf"
status=0
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$root/home" XDG_RUNTIME_DIR="$root/run" XDG_DATA_HOME="$root/data" \
    XDG_CONFIG_HOME="$root/config" XDG_STATE_HOME="$root/state" XDG_CACHE_HOME="$root/cache" LIMIT="${LIMIT:-40}" \
    GSETTINGS_BACKEND=keyfile GTK_A11Y=none DBUS_SYSTEM_BUS_ADDRESS="unix:path=$root/run/system" XDG_CURRENT_DESKTOP=GNOME XDG_DATA_DIRS=/usr/local/share:/usr/share \
    timeout 110 dbus-run-session --config-file="$root/bus.conf" -- sh "$root/inner.sh" "$perch" || status=$?
rm -rf "$root"
exit $status
