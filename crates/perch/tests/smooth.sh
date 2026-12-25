#!/bin/sh
# Scrolls every page of the window in a private headless GNOME Shell and prints how long
# its frames take. Run it on a real machine, whose graphics it then uses; it touches
# nothing of the running session. The programs are from a build with debug assertions:
#     crates/perch/tests/smooth.sh DIR_WITH_PERCH_AND_FAKE_DAEMON [RENDERER]
# RENDERER is a GSK_RENDERER, such as cairo, ngl or vulkan; without it Perch chooses.
# SCALE=1.25 sets the screen's scale, and SHOT=FILE.png saves the Overview as drawn there.
set -eu
bin=$(readlink -f "$1")
if [ "${3:-}" != --inside ]; then
    root=$(mktemp -d)
    system=
    trap '[ -z "$system" ] || kill "$system"; rm -rf "$root"' EXIT
    mkdir -m 700 "$root/run"
    # A bus that can start nothing, so that no desktop services come up behind the test.
    cat >"$root/bus.conf" <<BUS
<busconfig>
  <type>session</type>
  <listen>unix:dir=$root/run</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
BUS
    # GNOME Shell will not start without a system bus, so it gets an empty one.
    sed "s|<listen>.*</listen>|<listen>unix:path=$root/run/system</listen>|" \
        "$root/bus.conf" >"$root/system.conf"
    dbus-daemon --config-file="$root/system.conf" --nofork &
    system=$!
    env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$root" XDG_RUNTIME_DIR="$root/run" \
        XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data" XDG_STATE_HOME="$root/state" \
        XDG_CACHE_HOME="$root/cache" GSETTINGS_BACKEND=memory NO_AT_BRIDGE=1 GTK_A11Y=none \
        DBUS_SYSTEM_BUS_ADDRESS="unix:path=$root/run/system" SIZE="${SIZE:-1920x1200}" PAGES="${PAGES:-}" WRAP="${WRAP:-}" \
        SCALE="${SCALE:-1}" PERCH_PICTURE="${SHOT:-}" \
        dbus-run-session --config-file="$root/bus.conf" -- sh "$0" "$bin" "${2:-}" --inside
    exit
fi
shell= daemon= app=
trap 'for p in $app $daemon $shell; do kill "$p" 2>/dev/null || :; done; wait' EXIT
gnome-shell --headless --no-x11 --wayland-display perch-smooth --virtual-monitor "$SIZE" \
    >"$HOME/shell.log" 2>&1 &
shell=$!
i=0
until [ -S "$XDG_RUNTIME_DIR/perch-smooth" ]; do
    i=$((i + 1))
    [ $i -lt 150 ] || { tail -5 "$HOME/shell.log"; exit 1; }
    sleep 0.2
done
if [ "$SCALE" != 1 ]; then
    display() {
        gdbus call --session --dest org.gnome.Mutter.DisplayConfig \
            --object-path /org/gnome/Mutter/DisplayConfig --method "org.gnome.Mutter.DisplayConfig.$@"
    }
    gdbus wait --session --timeout 20 org.gnome.Mutter.DisplayConfig
    now=$(display GetCurrentState)
    serial=$(echo "$now" | sed 's/^(uint32 \([0-9]*\).*/\1/')
    name=$(echo "$now" | sed "s/^[^']*'\([^']*\)'.*/\1/")
    mode=$(echo "$now" | grep -o "'[0-9]*x[0-9]*@[0-9.]*'" | head -n 1)
    scale=$(echo "$now" | grep -o '[0-9.]\{6,\}' | awk -v s="$SCALE" '($1 - s) ^ 2 < 0.0001 {print; exit}')
    display ApplyMonitorsConfig "$serial" 1 "[(0, 0, ${scale:-$SCALE}, 0, true, [('$name', $mode, {})])]" '{}' >/dev/null
fi
export PERCH_SMOOTH=1 WAYLAND_DISPLAY=perch-smooth GDK_BACKEND=wayland
[ -z "$2" ] || export GSK_RENDERER="$2"
"$bin/examples/fake_daemon" many >/dev/null &
daemon=$!
gdbus wait --session --timeout 10 org.perch.Monitor1
${WRAP:-} "$bin/perch" --tab overview >"$HOME/app.log" 2>&1 &
app=$!
gdbus wait --session --timeout 20 org.perch.Perch || { cat "$HOME/app.log"; exit 1; }
act() {
    gdbus call --session --dest org.perch.Perch --object-path /org/perch/Perch/window/1 \
        --method org.gtk.Actions.Activate "$1" "[${2:+<$2>}]" '{}' >/dev/null
}
sleep 3; kill -0 "$app" 2>/dev/null || { echo "perch ended:"; cat "$HOME/app.log"; tail -3 "$HOME/shell.log"; exit 1; }
act debug-maximize
sleep 1
[ -z "$PERCH_PICTURE" ] || act debug-picture
for page in ${PAGES:-overview apps processes startup installed cpu}; do
    act page "'$page'"
    sleep 1.5
    act debug-smooth
    sleep 3.6
done
grep -A1 '^ *s[ml]' "$HOME/app.log" || tail "$HOME/app.log"
echo "memory $(awk '/^VmRSS/ {print int($2 / 1024)}' "/proc/$app/status") MB"
