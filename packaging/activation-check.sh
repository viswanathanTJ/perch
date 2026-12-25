#!/bin/sh
# Runs on a private session bus: a first GetTotals must start perchd from its service file.
set -eu
bus() {
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
        --method "org.freedesktop.DBus.$1" org.perch.Monitor1
}
[ "$(bus NameHasOwner)" = "(false,)" ] || { echo "perchd is already on the bus" >&2; exit 1; }
reply=$(gdbus call --session --dest org.perch.Monitor1 --object-path /org/perch/Monitor1 \
    --method org.perch.Monitor1.GetTotals)
pid=$(bus GetConnectionUnixProcessID | sed 's/.*uint32 \([0-9]*\).*/\1/')
trap 'kill "$pid"' EXIT
exe=$(readlink "/proc/$pid/exe")
echo "GetTotals answered by $exe: $(printf %s "$reply" | cut -c1-70)..."
[ "$exe" = /usr/bin/perchd ]
case $reply in *'"cpu":'*) ;; *) echo "reply is not Totals JSON" >&2; exit 1 ;; esac
