# Run by the packages as root after an install or upgrade (deb postinst, rpm %posttrans):
# a perchd left running from the version before is replaced, as it cannot answer the new
# window. Nothing here may fail the transaction, and with nobody logged in it does nothing.
if [ -d /run/systemd/system ]; then
    for unit in $(timeout 10 systemctl list-units --plain --no-legend --state=active 'user@*.service' 2>/dev/null | cut -d' ' -f1); do
        uid=${unit#user@}
        uid=${uid%.service}
        timeout 10 systemctl --user --machine="$uid@.host" daemon-reload >/dev/null 2>&1 || true
        timeout 30 systemctl --user --machine="$uid@.host" try-restart perchd.service >/dev/null 2>&1 || true
    done
fi
# Whatever still runs the replaced file (not started by systemd, or its manager could not
# be reached) is asked to quit. D-Bus starts the new one at the next call.
for exe in /proc/[0-9]*/exe; do
    if [ "$(readlink "$exe" 2>/dev/null)" = "/usr/bin/perchd (deleted)" ]; then
        pid=${exe#/proc/}
        kill "${pid%/exe}" 2>/dev/null || true
    fi
done
