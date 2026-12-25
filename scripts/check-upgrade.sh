#!/bin/sh
# Upgrades OLD_PACKAGE to the package in dist/ in a fresh stock container.
#   scripts/check-upgrade.sh ubuntu|fedora OLD_PACKAGE
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
case ${1:-} in
ubuntu) image=docker.io/library/ubuntu:26.04 ;;
fedora) image=registry.fedoraproject.org/fedora:44 ;;
*) echo "usage: check-upgrade.sh ubuntu|fedora OLD_PACKAGE" >&2; exit 2 ;;
esac
[ -f "${2:-}" ] || { echo "check-upgrade.sh: no old package given" >&2; exit 2; }

store=${PERCH_CONTAINERS:-$HOME/.cache/perch-containers}
cache=$store/pkgs-$1
mkdir -p "$cache/partial"
ctx=$(mktemp -d)
trap 'rm -rf "$ctx"' EXIT
gcc -shared -fPIC -nostdlib -o "$ctx/nochown.so" "$here/scripts/images/nochown.c"
cp "$2" "$ctx/"
podman --root "$store/root" --runroot "$store/run" --storage-driver overlay \
    --storage-opt overlay.ignore_chown_errors=true \
    run --rm --init --memory 2g -v "$here:/src:ro" -v "$ctx:/opt/perch:ro" -v "$cache:/pkgcache" -e PERCH_PKGCACHE=/pkgcache \
    -e PERCH_PRELOAD=/opt/perch/nochown.so "$image" sh /src/packaging/verify-upgrade.sh "$1" "/opt/perch/$(basename "$2")"
