#!/bin/sh
# The real daemon and window together: finds a process by search and stops it with the keyboard.
# Container only, where Stop can reach nothing but what this script starts. Needs xdotool:
#     scripts/dev.sh ubuntu sh -c 'apt-get update -qq && apt-get install -yqq xdotool >/dev/null && crates/perch/tests/e2e.sh'
set -eu
cd "$(dirname "$0")/../../.."
[ -f /run/.containerenv ] || { echo "runs only in a container" >&2; exit 2; }
if [ "${1:-}" != --inside ]; then
    cargo build -q --release -p perch -p perchd
    exec xvfb-run -a -s '-screen 0 1080x820x24' dbus-run-session -- sh crates/perch/tests/e2e.sh --inside
fi
bin=${CARGO_TARGET_DIR:-target}/release
out=dist/shots/$(. /etc/os-release && echo "$ID")
mkdir -p "$out"
XDG_CONFIG_HOME=$(mktemp -d) XDG_STATE_HOME=$(mktemp -d)
export XDG_CONFIG_HOME XDG_STATE_HOME GDK_BACKEND=x11 NO_AT_BRIDGE=1 GTK_A11Y=none
"$bin/perchd" & daemon=$!
# Detached, as whatever shares a tree with perchd is protected.
setsid -f sleep 987; victim=$(pgrep -xf 'sleep 987')
setsid -f sleep 986; bystander=$(pgrep -xf 'sleep 986')
gdbus wait --session --timeout 10 org.perch.Monitor1
"$bin/perch" --tab processes & app=$!
trap 'kill $app $daemon $bystander 2>/dev/null || :' EXIT
sleep 5
import -window root "$out/e2e-all.png"
shot() { import -window root "$out/e2e-$1.png"; }
alive() { [ -d "/proc/$1" ] && ! grep -q '^State:.Z' "/proc/$1/status"; }
fail() { echo "FAIL: $*"; exit 1; }
xdotool key ctrl+f; xdotool type "sleep 987"; sleep 3; shot search
# Down goes into the list and takes the first row, which is the only match.
xdotool key Down; sleep 1
xdotool key Delete Delete; sleep 0.3; shot armed
alive "$victim" || fail "a double press stopped it"
sleep 0.5; xdotool key Delete; sleep 2; shot stopped
alive "$victim" && fail "still running"
alive "$bystander" || fail "stopped the wrong process"
grep 'Signalled' "$XDG_STATE_HOME/perch/actions.log"
echo "ok: stopped only the chosen process"
awk '/VmRSS/ {print "window " $2 " kB"}' "/proc/$app/status"
awk '/VmRSS/ {print "daemon " $2 " kB"}' "/proc/$daemon/status"
# Processor time of the window over 20 s on screen, showing every process.
xdotool key ctrl+f ctrl+a BackSpace; sleep 3
ticks() { awk '{print $14 + $15}' "/proc/$app/stat"; }
before=$(ticks); sleep 20; after=$(ticks)
echo "window CPU on Processes: $(( (after - before) * 100 / $(getconf CLK_TCK) / 20 ))% of one core"
