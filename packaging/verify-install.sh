#!/bin/sh
# Installs dist/'s package into the container it runs in, checks it, removes it.
# The container is thrown away afterwards. Use scripts/check-install.sh.
set -eu
distro=$1
root=$(cd "$(dirname "$0")/.." && pwd)
log=$(mktemp)

step() { echo "== $*"; }
die() { echo "FAIL: $*" >&2; exit 1; }
quiet() { "$@" > "$log" 2>&1 || { tail -n 40 "$log" >&2; die "$*"; }; }
# Rootless single-UID containers cannot chown; check-install.sh then supplies a stub.
pm() {
    if [ -n "${PERCH_PRELOAD:-}" ]; then quiet env LD_PRELOAD="$PERCH_PRELOAD" "$@"; else quiet "$@"; fi
}
one() { [ $# = 1 ] && [ -f "$1" ] || die "want exactly one package in dist/, found: $*"; echo "$1"; }

case $distro in
ubuntu)
    pkg=$(one "$root"/dist/perch_*.deb)
    export DEBIAN_FRONTEND=noninteractive
    apt() {
        pm apt-get -q -o APT::Sandbox::User=root -o Dpkg::Use-Pty=0 \
            ${PERCH_PKGCACHE:+-o Dir::Cache::Archives="$PERCH_PKGCACHE"} "$@"
    }
    step "install ${pkg##*/}"
    apt update
    apt install -y --no-install-recommends "$pkg"
    listing() { dpkg -L perch; }
    bad_owner() { dpkg-deb -c "$pkg" | awk '$2 != "root/root"'; }
    verify() { dpkg --verify perch; }
    remove() { pm dpkg --purge perch; }
    tools() { apt install -y --no-install-recommends desktop-file-utils appstream dbus libglib2.0-bin systemd; }
    ;;
fedora)
    pkg=$(one "$root"/dist/perch-*.rpm)
    dnf_() {
        pm dnf -y --setopt=install_weak_deps=False \
            ${PERCH_PKGCACHE:+--setopt=keepcache=True --setopt=system_cachedir="$PERCH_PKGCACHE"} "$@"
    }
    step "install ${pkg##*/}"
    dnf_ install "$pkg"
    listing() { rpm -ql perch; }
    bad_owner() { rpm -qlvp "$pkg" | awk '$3 != "root" || $4 != "root"'; }
    verify() { rpm -V perch; }
    remove() { pm rpm -e perch; }
    tools() { dnf_ install desktop-file-utils appstream dbus-daemon glib2 systemd; }
    ;;
*) die "unknown distro $distro" ;;
esac

step "files"
files=$(mktemp)
listing | while IFS= read -r f; do
    if [ -f "$f" ]; then echo "$f"; fi
done > "$files"
cat "$files"
for f in /usr/bin/perch /usr/bin/perchd /usr/libexec/perch-admin \
    /usr/share/polkit-1/actions/org.perch.admin.policy \
    /usr/share/applications/org.perch.Perch.desktop \
    /usr/share/metainfo/org.perch.Perch.metainfo.xml \
    /usr/share/gnome-shell/extensions/perch@perch.org/metadata.json \
    /usr/share/gnome-shell/extensions/perch@perch.org/extension.js \
    /usr/share/dbus-1/services/org.perch.Monitor1.service \
    /usr/lib/systemd/user/perchd.service \
    /usr/share/doc/perch/copyright; do
    grep -qxF "$f" "$files" || die "not installed: $f"
done
grep -q '^/usr/share/icons/hicolor/' "$files" || die "no icon installed"
[ -z "$(bad_owner)" ] || die "not root:root: $(bad_owner)"
# Any output is a mismatch, whatever the exit status says.
out=$(verify 2>&1) && [ -z "$out" ] || die "installed files do not match the package: $out"
for b in /usr/bin/perch /usr/bin/perchd /usr/libexec/perch-admin; do
    if ldd "$b" | grep 'not found'; then die "$b has unresolved libraries"; fi
done
[ -x /usr/bin/pkexec ] || die "no pkexec, so the window cannot start perch-admin"

step "perch-admin"
# Root here; made to look as if another user had asked, so these processes are listed.
out=$(printf '\n\n' | PKEXEC_UID=12345 /usr/libexec/perch-admin)
[ "$(echo "$out" | wc -l)" = 2 ] || die "want a line for each line, got: $out"
case $out in *'"processes":[{"id":'*'"rss":'*) ;; *) die "no processes: $out" ;; esac

# Installed after the package, so they cannot hide a dependency it forgot to declare.
tools

step "desktop-file-validate"
desktop-file-validate /usr/share/applications/org.perch.Perch.desktop || die "desktop file"
step "appstreamcli validate"
appstreamcli validate --no-net --override=url-homepage-missing=info /usr/share/metainfo/org.perch.Perch.metainfo.xml || die "metainfo"

HOME=$(mktemp -d)
export HOME XDG_RUNTIME_DIR="$HOME/run" XDG_CONFIG_HOME="$HOME/config" XDG_STATE_HOME="$HOME/state"
mkdir -m 700 "$XDG_RUNTIME_DIR"

step "systemd-analyze --user verify"
if command -v systemd-analyze > /dev/null; then
    systemd-analyze --user verify /usr/lib/systemd/user/perchd.service || die "unit file"
else
    echo "SKIP: no systemd-analyze"
fi

step "D-Bus activation"
dbus-run-session -- sh "$root/packaging/activation-check.sh" || die "activation"

step "uninstall"
remove
while IFS= read -r f; do
    [ ! -e "$f" ] || die "left behind: $f"
done < "$files"
left=$(find /usr /etc /var /opt -xdev -iname '*perch*' ! -path '/var/log/*' ! -path '/var/cache/*' ! -path '/opt/perch*')
[ -z "$left" ] || die "left behind: $left"
step "PASS $distro"
