#!/bin/sh
# Fails if perchd holds 10 MB of RAM or more after answering every read call.
#   packaging/rss-check.sh target/release/perchd
set -eu
limit_kb=10240
bin=$(readlink -f "$1")
if [ -z "${PERCH_RSS_BUS:-}" ]; then
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    HOME=$tmp XDG_CONFIG_HOME=$tmp/config XDG_STATE_HOME=$tmp/state PERCH_RSS_BUS=1 \
        dbus-run-session -- sh "$0" "$bin"
    exit
fi

call() {
    method=$1
    shift
    gdbus call --session --dest org.perch.Monitor1 --object-path /org/perch/Monitor1 \
        --method "org.perch.Monitor1.$method" "$@" > /dev/null
}
"$bin" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
gdbus wait --session --timeout 10 org.perch.Monitor1
for _ in 1 2 3; do
    for m in GetTotals GetApps GetNetApps GetIdle GetHardware; do call "$m"; done
    call GetTopApps cpu 8
    for r in five-minutes hour twelve-hours; do call GetHistory "$r"; done
    sleep 2
done
[ "$(readlink "/proc/$pid/exe")" = "$bin" ] || { echo "rss-check: pid $pid is not $bin" >&2; exit 1; }
rss=$(awk '/^VmRSS:/ {print $2}' "/proc/$pid/status")
peak=$(awk '/^VmHWM:/ {print $2}' "/proc/$pid/status")
echo "rss-check: perchd VmRSS $rss kB, peak $peak kB, limit $limit_kb kB"
[ "$rss" -lt "$limit_kb" ]
