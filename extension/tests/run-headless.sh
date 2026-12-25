#!/bin/sh
# The extension's tests: the gjs unit tests, and each part of parts/ in its own private headless
# GNOME Shell. Independent parts run side by side.
#   extension/tests/run-headless.sh [screenshot-dir]
# PERCHD=/path/to/perchd overrides the daemon binary; PERCH_PARTS="bar lists" picks parts;
# PERCH_JOBS=1 runs one at a time (default 3); PERCH_TEXT_SCALE=1.25 tries Large Text;
# PERCH_SHELL_MODE=ubuntu runs Ubuntu's session (Yaru theme and its extensions); PERCH_SLOW=1
# adds a minute to prove the window resend timer is gone after disable.
# Takes about two minutes, mostly waiting for that real 60 s resend.
set -eu
tests=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$tests/../.." && pwd)
out=${1:-$repo/target/headless}
perchd=${PERCHD:-$repo/target/debug/perchd}
[ -x "$perchd" ] || (cd "$repo" && cargo build -j3 -p perchd)
mkdir -p "$out"
out=$(cd "$out" && pwd)

# The real part needs the real daemon isolated, which real-daemon.sh sets up.
parts=${PERCH_PARTS:-$(cd "$tests/parts" && for f in *.js; do [ "$f" = real.js ] || printf '%s ' "${f%.js}"; done)}

status=0
for t in "$tests"/*.test.js; do
    gjs -m "$t" || status=1
done

printf '%s\n' $parts | xargs -P "${PERCH_JOBS:-3}" -I {} sh -c '
    "$0/sandbox.sh" {} "$1" "$2" > "$1/{}.log" 2>&1 || { echo {} >> "$1/failed"; }
' "$tests" "$out" "$perchd"

for part in $parts; do
    echo "== $part"
    grep -E '^(FAIL|note|GNOME Shell|PASS|[0-9]+ check)' "$out/$part.log" || tail -n 5 "$out/$part.log"
    echo "   $(grep -c '^ok ' "$out/$part.log") checks passed"
done
if [ -e "$out/failed" ]; then
    echo "failed parts: $(tr '\n' ' ' < "$out/failed")"
    rm "$out/failed"
    status=1
fi
[ "$status" != 0 ] || echo PASS
exit $status
