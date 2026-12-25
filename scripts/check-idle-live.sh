#!/bin/sh
# Asks a running perchd about a process left behind by a closed terminal, on a private bus:
# GetApps and GetIdle must both call it unused, for the same reason. Run it on the host,
# as it needs a systemd scope, with a debug build: only that can shorten the idle rules.
#   scripts/check-idle-live.sh PERCHD
set -eu
if [ -z "${INSIDE:-}" ]; then
    [ -x "${1:-}" ] || { echo "usage: check-idle-live.sh DEBUG_PERCHD" >&2; exit 2; }
    tmp=$(mktemp -d)
    # A terminal's scope holding one process with no terminal left, as after closing one.
    left=$(systemd-run --user --scope --quiet --unit="vte-spawn-perchtest-$$" \
        sh -c 'setsid sleep 180 </dev/null >/dev/null 2>&1 & echo $!')
    trap 'kill "$left" 2>/dev/null || true; rm -rf "$tmp"' EXIT
    # An hour is the lowest age the rules allow, which the test's pace makes 24 s.
    mkdir -p "$tmp/config/perch"
    printf '[idle]\nmin_age_hours = 1\n[probe]\nenabled = false\n' > "$tmp/config/perch/config.toml"
    HOME=$tmp XDG_CONFIG_HOME=$tmp/config XDG_STATE_HOME=$tmp/state PERCH_TEST_PACE=150 \
        LEFT=$left INSIDE=1 dbus-run-session -- sh "$0" "$1"
    exit
fi
"$1" & daemon=$!
trap 'kill $daemon 2>/dev/null || true' EXIT
gdbus wait --session --timeout 10 org.perch.Monitor1
call() {
    busctl --user --json=short call org.perch.Monitor1 /org/perch/Monitor1 org.perch.Monitor1 "$1"
}
# The shortened rules want 24 s of history, and the process that old.
sleep 32
# Only this test's own process is looked at and shown.
{ call GetApps; call GetIdle; } | python3 -I -c '
import json, os, sys
pid = int(os.environ["LEFT"])
apps, idle = (json.loads(json.loads(line)["data"][0]) for line in sys.stdin)
mine = lambda app: any(p["id"].startswith(f"{pid}:") for p in app["processes"])
app = next(a for a in apps["apps"] if mine(a))
listed = next((i for i in idle["apps"] if mine(i["app"])), None)
print("GetApps: unused", app["unused"], "idle_for", app["idle_for"])
print("GetIdle: ready", idle["ready"], "reason", listed and listed["reason"],
      "idle_for", listed and listed["idle_for"])
good = listed and app["unused"] == listed["reason"] == "terminal-closed" \
    and app["idle_for"] >= 24 and abs(app["idle_for"] - listed["idle_for"]) <= 2
sys.exit(0 if good else "check-idle-live.sh: FAIL")
'
echo "check-idle-live.sh: PASS"
