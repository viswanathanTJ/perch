#!/bin/sh
# The extension against the real perchd, where the other tests use --mock or a stand-in: every
# bar item and panel, Stop on a process the test started, moving items, and keep awake.
#   extension/tests/real-daemon.sh [path/to/perchd]     about a minute, private headless shell
#
# The daemon gets a PID namespace of its own, so it can see, and stop, only what the test
# started: no name of a process on this machine gets into the test. No pictures are taken and
# no hardware facts are printed, since the network's name the machine's own interfaces.
# Its system bus is the sandbox's, so keep awake asks a stand-in and not logind. Its internet
# health check does go out, as in normal use.
set -eu
tests=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$tests/../.." && pwd)
perchd=${1:-$repo/target/debug/perchd}
[ -x "$perchd" ] || (cd "$repo" && cargo build -j3 -p perchd)

# On disk, so that the burner's writes count as disk use; a tmpfs would not.
work=$repo/target/real-daemon
rm -rf "$work"
mkdir -p "$work/burn"

isolate="bwrap --dev-bind / / --unshare-pid --proc /proc --"
if ! $isolate true 2> /dev/null; then
    # A container of its own is a PID namespace of its own; a toolbox shares the machine's.
    if [ -e /run/.containerenv ] && ! grep -qxE 'systemd|init' /proc/1/comm; then
        isolate=
    else
        echo 'This needs bwrap, to give perchd a PID namespace of its own.' >&2
        exit 1
    fi
fi
# Stands in for perchd in the activation file, which appends --mock: that is dropped here.
printf '#!/bin/sh\nexec %s sh "%s/real-daemon/inside.sh" "%s" "%s/burn"\n' \
    "$isolate" "$tests" "$perchd" "$work" > "$work/perchd"
chmod +x "$work/perchd"

status=0
"$tests/sandbox.sh" real "$work" "$work/perchd" > "$work/real.log" 2>&1 || status=$?
rm -rf "$work/burn"
grep -E '^(ok|FAIL|note|GNOME Shell|PASS|[0-9]+ check)' "$work/real.log" || tail -n 5 "$work/real.log"
exit "$status"
