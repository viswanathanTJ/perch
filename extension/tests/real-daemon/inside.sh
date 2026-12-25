# inside.sh PERCHD BURN_DIR - runs inside the daemon's PID namespace. Starts two burners as
# nobody's children, so that each is an app of its own and never part of perchd, then becomes
# perchd. The names are what the test looks for.
here=$(dirname "$0")
for k in a b; do
    cp "$here/burner.py" "$XDG_RUNTIME_DIR/perch_burner_$k.py"
    (python3 "$XDG_RUNTIME_DIR/perch_burner_$k.py" "$k" "$2" > /dev/null 2>&1 &)
done
exec "$1"
