#!/bin/sh
# Fails if perchd, with only the top bar listening, uses more than 0.3 % of a core.
# The target is 0.2 %; the rest allows for a slower or busier machine. Above the limit
# on a machine with more than one runnable task for every two CPUs, it exits 77
# (inconclusive), as contention inflates CPU time. Takes about 80 s.
#   packaging/idle-check.sh target/release/perchd
set -eu
limit=0.3
warmup=20
seconds=60
bin=$(readlink -f "$1")
if [ -z "${PERCH_IDLE_BUS:-}" ]; then
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    mkdir -p "$tmp/config/perch"
    # No latency probe, so that the figure does not depend on the network.
    printf '[probe]\nenabled = false\n' > "$tmp/config/perch/config.toml"
    HOME=$tmp XDG_CONFIG_HOME=$tmp/config XDG_STATE_HOME=$tmp/state PERCH_IDLE_BUS=1 \
        dbus-run-session -- sh "$0" "$bin"
    exit
fi

# What a scan of the processes costs depends on how many there are, and a container has
# hardly any: make up the number a desktop has.
set -- /proc/[0-9]*
others=
missing=$((500 - $#))
while [ "$missing" -gt 0 ]; do
    sleep 200 &
    others="$others $!"
    missing=$((missing - 1))
done

"$bin" &
pid=$!
# Nothing here but what this script started.
trap 'kill $pid $others 2>/dev/null || true' EXIT
gdbus wait --session --timeout 10 org.perch.Monitor1
# The top bar asks once and then listens for the signal, which is sent whether or not
# anyone does.
gdbus call --session --dest org.perch.Monitor1 --object-path /org/perch/Monitor1 \
    --method org.perch.Monitor1.GetTotals > /dev/null
# CPU the daemon has used, in clock ticks, its ended threads included.
ticks() { awk '{sub(/.*\) /, ""); print $12 + $13}' "/proc/$pid/stat"; }
uptime_s() { cut -d' ' -f1 /proc/uptime; }

sleep "$warmup"
from=$(uptime_s)
before=$(ticks)
sleep "$seconds"
after=$(ticks)
to=$(uptime_s)
[ "$(readlink "/proc/$pid/exe")" = "$bin" ] || { echo "idle-check: pid $pid is not $bin" >&2; exit 1; }

load=$(cut -d' ' -f1 /proc/loadavg)
awk -v ticks=$((after - before)) -v hz="$(getconf CLK_TCK)" -v from="$from" -v to="$to" \
    -v limit="$limit" -v tasks="$load" -v cpus="$(nproc)" 'BEGIN {
    used = 100 * ticks / hz / (to - from)
    printf "idle-check: perchd used %.3f %% of a core over %.0f s, limit %s %%, load %s on %d CPUs\n",
        used, to - from, limit, tasks, cpus
    if (used <= limit) exit 0
    if (tasks > cpus / 2) {
        print "idle-check: inconclusive, the machine is too busy to tell"
        exit 77
    }
    exit 1
}'
