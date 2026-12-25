#!/bin/sh
# In a throwaway container: upgrades an older package to the one in dist/, once with
# nobody logged in and once with the old perchd running, which must not stay. Use
# scripts/check-upgrade.sh. A user manager cannot run here, so restarting the systemd
# unit is not covered.
#   verify-upgrade.sh ubuntu|fedora OLD_PACKAGE
set -eu
distro=$1 old=$2
root=$(cd "$(dirname "$0")/.." && pwd)
log=$(mktemp)

step() { echo "== $*"; }
die() { echo "FAIL: $*" >&2; exit 1; }
quiet() { "$@" > "$log" 2>&1 || { tail -n 40 "$log" >&2; die "$*"; }; }
pm() {
    if [ -n "${PERCH_PRELOAD:-}" ]; then quiet env LD_PRELOAD="$PERCH_PRELOAD" "$@"; else quiet "$@"; fi
}

case $distro in
ubuntu)
    export DEBIAN_FRONTEND=noninteractive
    new=$(echo "$root"/dist/perch_*.deb)
    install() {
        pm apt-get -q -o APT::Sandbox::User=root -o Dpkg::Use-Pty=0 \
            ${PERCH_PKGCACHE:+-o Dir::Cache::Archives="$PERCH_PKGCACHE"} \
            install -y --no-install-recommends --allow-downgrades "$1"
    }
    remove() { pm dpkg --purge perch; }
    tools() {
        pm apt-get -q -o APT::Sandbox::User=root -o Dpkg::Use-Pty=0 \
            ${PERCH_PKGCACHE:+-o Dir::Cache::Archives="$PERCH_PKGCACHE"} \
            install -y --no-install-recommends dbus libglib2.0-bin
    }
    version() { dpkg-query -W -f '${Version}' perch; }
    ;;
fedora)
    new=$(echo "$root"/dist/perch-*.rpm)
    dnf_() {
        pm dnf -y --setopt=install_weak_deps=False \
            ${PERCH_PKGCACHE:+--setopt=keepcache=True --setopt=system_cachedir="$PERCH_PKGCACHE"} "$@"
    }
    install() {
        if rpm -q perch >/dev/null 2>&1; then pm rpm -U --oldpackage "$1"; else dnf_ install "$1"; fi
    }
    remove() { pm rpm -e perch; }
    tools() { dnf_ install dbus-daemon glib2; }
    version() { rpm -q --qf '%{VERSION}' perch; }
    ;;
*) die "unknown distro $distro" ;;
esac
[ -f "$new" ] || die "want exactly one package in dist/, found: $new"
[ -f "$old" ] || die "no such package: $old"

call() {
    gdbus call --session --dest org.perch.Monitor1 --object-path /org/perch/Monitor1 \
        --method "org.perch.Monitor1.$1"
}
has_hardware() {
    case $(call GetHardware) in *'"batteries"'*) ;; *) die "GetHardware: no answer" ;; esac
}
owner() {
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.GetConnectionUnixProcessID org.perch.Monitor1 |
        sed 's/.*uint32 \([0-9]*\).*/\1/'
}
exe() { readlink "/proc/$1/exe"; }

step "upgrade with nobody logged in"
[ "$distro" != ubuntu ] || pm apt-get -q -o APT::Sandbox::User=root update
install "$old"
echo "installed $(version)"
install "$new"
echo "upgraded to $(version)"
[ "$(/usr/bin/perchd --version)" != "" ] || die "no perchd"
remove

step "upgrade while the old perchd is running"
install "$old"
tools
HOME=$(mktemp -d)
export HOME XDG_CONFIG_HOME="$HOME/config" XDG_STATE_HOME="$HOME/state"
# A bus of its own, which starts services itself.
DBUS_SESSION_BUS_ADDRESS=$(dbus-daemon --session --fork --print-address=1 --print-pid=3 3>"$HOME/bus.pid")
export DBUS_SESSION_BUS_ADDRESS
call GetTotals >/dev/null
before=$(owner)
[ "$(exe "$before")" = /usr/bin/perchd ] || die "pid $before is not perchd"
was=$(version)
echo "old perchd $(version) is pid $before"
install "$new"
running() { [ -d "/proc/$1" ] && ! grep -q '^State:.Z' "/proc/$1/status"; }
i=0
while running "$before"; do
    i=$((i + 1))
    [ $i -lt 50 ] || die "the old perchd is still running"
    sleep 0.1
done
has_hardware
after=$(owner)
[ "$after" != "$before" ] && [ "$(exe "$after")" = /usr/bin/perchd ] || die "not the new perchd"
[ "$(version)" != "$was" ] || die "still $was"
echo "upgraded to $(version): pid $before quit, the next call started pid $after with GetHardware"
kill "$after" "$(cat "$HOME/bus.pid")"
remove

step "PASS $distro"
