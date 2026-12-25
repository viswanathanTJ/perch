#!/bin/sh
# Installs, checks and uninstalls the package from dist/ in a fresh stock container.
#   scripts/check-install.sh ubuntu|fedora          starts the container with podman
#   scripts/check-install.sh --here ubuntu|fedora   already inside a throwaway one (CI)
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
inside=
if [ "${1:-}" = --here ]; then inside=1; shift; fi
case ${1:-} in
ubuntu) image=docker.io/library/ubuntu:26.04 ;;
fedora) image=registry.fedoraproject.org/fedora:44 ;;
*) echo "usage: check-install.sh [--here] ubuntu|fedora" >&2; exit 2 ;;
esac
if [ -n "$inside" ]; then
    # It installs and removes packages, so never on a real machine.
    [ -f /run/.containerenv ] || [ -f /.dockerenv ] || { echo "--here only runs in a container" >&2; exit 2; }
    exec sh "$here/packaging/verify-install.sh" "$1"
fi

store=${PERCH_CONTAINERS:-$HOME/.cache/perch-containers}
# Keeps downloads between runs. The container and dependency resolution stay fresh.
cache=$store/pkgs-$1
mkdir -p "$cache/partial"
ctx=$(mktemp -d)
trap 'rm -rf "$ctx"' EXIT
gcc -shared -fPIC -nostdlib -o "$ctx/nochown.so" "$here/scripts/images/nochown.c"
podman --root "$store/root" --runroot "$store/run" --storage-driver overlay \
    --storage-opt overlay.ignore_chown_errors=true \
    run --rm --init --memory 2g -v "$here:/src:ro" -v "$ctx:/opt/perch:ro" -v "$cache:/pkgcache" -e PERCH_PKGCACHE=/pkgcache \
    -e PERCH_PRELOAD=/opt/perch/nochown.so "$image" sh /src/packaging/verify-install.sh "$1"
