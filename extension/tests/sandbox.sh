#!/bin/sh
# One test part in its own headless GNOME Shell: own session and system bus, own HOME and XDG
# directories, keyfile settings. Nothing here touches the running session.
#   sandbox.sh <part> <screenshot-dir> <perchd>
set -eu
tests=$(cd "$(dirname "$0")" && pwd)
part=$1
out=$2
perchd=$3
root=$(mktemp -d "${TMPDIR:-/tmp}/perch-headless.XXXXXX")

system_bus_pid=
cleanup() {
    [ -z "$system_bus_pid" ] || kill "$system_bus_pid" 2>/dev/null || true
    # Whatever still carries this run's runtime directory was started by this run.
    for p in /proc/[0-9]*; do
        if tr '\0' '\n' 2>/dev/null < "$p/environ" | grep -qx "XDG_RUNTIME_DIR=$root/run"; then
            kill "${p#/proc/}" 2>/dev/null || true
        fi
    done
    rm -rf "$root"
}
trap cleanup EXIT INT TERM

mkdir -m 700 "$root/run"
data=$root/data
mkdir -p "$root/home/Desktop" "$root/bin" "$root/state" "$root/cache" "$root/config/glib-2.0/settings" \
    "$data/gnome-shell/extensions" "$data/dbus-1/services" "$data/applications"
cp -r "$tests/../perch@perch.org" "$tests/helper/perch-test@perch.org" "$data/gnome-shell/extensions/"

cat > "$root/config/glib-2.0/settings/keyfile" <<K
[org/gnome/shell]
enabled-extensions=['perch@perch.org', 'perch-test@perch.org']
disable-user-extensions=false
welcome-dialog-last-shown-version='999'

[org/gnome/desktop/interface]
enable-animations=false
enable-hot-corners=false
text-scaling-factor=${PERCH_TEXT_SCALE:-1.0}
K

# Only Perch can be activated on this bus, so no desktop services start behind the test.
cat > "$root/bus.conf" <<C
<busconfig>
  <type>session</type>
  <listen>unix:dir=$root/run</listen>
  <servicedir>$data/dbus-1/services</servicedir>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
C

printf '[D-BUS Service]\nName=org.perch.Monitor1\nExec=%s --mock\n' "$perchd" > "$data/dbus-1/services/org.perch.Monitor1.service"

# A Perch installed on this machine must not be the window the test opens.
printf '[Desktop Entry]\nType=Application\nName=Perch\nHidden=true\n' > "$data/applications/org.perch.Perch.desktop"

# Stands in for the Perch window: records that it was started.
printf '#!/bin/sh\necho "${1:-path}" >> "%s/launched"\n' "$root" > "$root/bin/perch"
chmod +x "$root/bin/perch"

# An empty system bus: on the real one the test shell would offer itself as NetworkManager
# secret agent and polkit agent. A container has no system bus at all.
sed -e "s|<listen>.*</listen>|<listen>unix:path=$root/run/system</listen>|" -e '/<servicedir>/d' \
    "$root/bus.conf" > "$root/system.conf"
dbus-daemon --config-file="$root/system.conf" --nofork &
system_bus_pid=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do
    [ -S "$root/run/system" ] && break
    sleep 0.2
done

mode=${PERCH_SHELL_MODE:-user}
desktop=GNOME
[ "$mode" != ubuntu ] || desktop=ubuntu:GNOME
# The small part checks that a long list stays on a small screen.
monitor=1440x1024
[ "$part" != small ] || monitor=1024x600

env -i PATH="$root/bin:/usr/local/bin:/usr/bin:/bin" LANG=C.UTF-8 HOME="$root/home" \
    XDG_RUNTIME_DIR="$root/run" XDG_DATA_HOME="$data" XDG_CONFIG_HOME="$root/config" \
    XDG_STATE_HOME="$root/state" XDG_CACHE_HOME="$root/cache" GSETTINGS_BACKEND=keyfile NO_AT_BRIDGE=1 \
    DBUS_SYSTEM_BUS_ADDRESS="unix:path=$root/run/system" PERCH_SLOW="${PERCH_SLOW:-}" PERCH_SHELL_MODE="$mode" \
    XDG_CURRENT_DESKTOP="$desktop" XDG_DATA_DIRS=/usr/local/share:/usr/share \
    timeout 300 dbus-run-session --config-file="$root/bus.conf" -- \
    gjs -m "$tests/driver.js" "$root" "$out" "$mode" "$part" "$monitor"
