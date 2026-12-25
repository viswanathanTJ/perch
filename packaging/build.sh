#!/bin/sh
# Compiles and packages for the distro it is running on. Use scripts/package.sh.
set -eu
umask 022
distro=$1
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
version=$(sed -n '/^\[workspace\.package\]/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[ -n "$version" ] || { echo "build.sh: no version in Cargo.toml" >&2; exit 1; }

cargo build --release --locked

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The debian/<package> layout is what dpkg-shlibdeps expects to be run beside.
stage=$work/debian/perch
sh packaging/stage.sh "$stage"
mkdir -p dist

case $distro in
ubuntu)
    arch=$(dpkg --print-architecture)
    printf 'Source: perch\n\nPackage: perch\nArchitecture: any\n' > "$work/debian/control"
    size=$(du -sk "$stage" | cut -f1)
    mkdir "$stage/DEBIAN" # also how dpkg-shlibdeps recognises a package root
    shlibs=$(cd "$work" && dpkg-shlibdeps -O debian/perch/usr/bin/perch debian/perch/usr/bin/perchd \
        debian/perch/usr/libexec/perch-admin)
    shlibs=${shlibs#shlibs:Depends=}
    cat > "$stage/DEBIAN/control" <<CONTROL
Package: perch
Version: $version-1
Architecture: $arch
Maintainer: Perch developers <perch@localhost>
Installed-Size: $size
Depends: $shlibs, gnome-shell (>= 45), hicolor-icon-theme, pkexec
Section: utils
Priority: optional
Description: Light system monitor for the GNOME top bar
 CPU, memory, disk and network in the GNOME top bar, with a window to find
 and stop processes that are running but not used.
CONTROL
    {
        printf '#!/bin/sh\nset -e\nif [ "$1" = configure ]; then\n'
        cat packaging/restart-perchd.sh
        printf 'fi\n'
    } > "$stage/DEBIAN/postinst"
    chmod 755 "$stage/DEBIAN/postinst"
    (cd "$stage" && find usr -type f -exec md5sum {} +) > "$stage/DEBIAN/md5sums"
    rm -f dist/perch_*.deb
    dpkg-deb --root-owner-group --build "$stage" "dist/perch_$version-1_$arch.deb"
    ;;
fedora)
    # Every staged file, plus the directories that are Perch's own.
    (cd "$stage" && {
        find . -type f | sed 's|^\.||; s|^/usr/share/doc/perch/copyright$|%license &|'
        find . -type d \( -name '*perch*' -o -path '*/perch@perch.org/*' \) | sed 's|^\.|%dir |'
    }) > "$work/files"
    rpmbuild -bb --quiet \
        --define "_topdir $work/rpm" --define "_buildhost localhost" --define "source_date_epoch_from_changelog 0" \
        --define "perch_version $version" --define "stage $stage" --define "filelist $work/files" \
        --define "restart_script $root/packaging/restart-perchd.sh" \
        packaging/perch.spec
    rm -f dist/perch-*.rpm
    cp "$work"/rpm/RPMS/*/perch-*.rpm dist/
    ;;
*) echo "build.sh: unknown distro $distro" >&2; exit 2 ;;
esac
ls -l dist
