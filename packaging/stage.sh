#!/bin/sh
# Lays out the installed tree under DESTDIR. Both packages are built from this one
# stage, so they cannot drift. Run `cargo build --release` first.
set -eu
umask 022
[ $# = 1 ] || { echo "usage: stage.sh DESTDIR" >&2; exit 2; }
dest=$1
root=$(cd "$(dirname "$0")/.." && pwd)
bin=${CARGO_TARGET_DIR:-$root/target}/release
data=$root/crates/perch/data
ext=$root/extension/perch@perch.org

die() { echo "stage.sh: $*" >&2; exit 1; }
put() { # mode source installed-path
    [ -f "$2" ] || die "missing $2"
    install -D -m "$1" "$2" "$dest$3"
}
put_tree() { # source-dir installed-dir
    [ -d "$1" ] && [ -n "$(find "$1" -type f)" ] || die "missing files in $1"
    find "$1" -type f | while IFS= read -r f; do put 644 "$f" "$2/${f#"$1"/}"; done
}

put 755 "$bin/perch" /usr/bin/perch
put 755 "$bin/perchd" /usr/bin/perchd
put 755 "$bin/perch-admin" /usr/libexec/perch-admin
put 644 "$root/packaging/org.perch.admin.policy" /usr/share/polkit-1/actions/org.perch.admin.policy
put 644 "$data/org.perch.Perch.desktop" /usr/share/applications/org.perch.Perch.desktop
put 644 "$data/org.perch.Perch.metainfo.xml" /usr/share/metainfo/org.perch.Perch.metainfo.xml
put_tree "$data/icons/hicolor" /usr/share/icons/hicolor
for f in metadata.json extension.js; do
    [ -f "$ext/$f" ] || die "missing $ext/$f"
done
put_tree "$ext" /usr/share/gnome-shell/extensions/perch@perch.org
put 644 "$root/packaging/org.perch.Monitor1.service" /usr/share/dbus-1/services/org.perch.Monitor1.service
put 644 "$root/packaging/perchd.service" /usr/lib/systemd/user/perchd.service
mkdir -p "$dest/usr/share/doc/perch"
cat "$root/packaging/copyright" "$root/packaging/COPYING" > "$dest/usr/share/doc/perch/copyright"
