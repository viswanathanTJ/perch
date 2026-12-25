#!/bin/sh
# Runs a command inside a distro's dev image, with this checkout mounted at /src.
#   scripts/dev.sh image ubuntu|fedora      build the image
#   scripts/dev.sh ubuntu|fedora CMD...     run CMD
# Each checkout and distro gets its own cargo target directory at /target.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
store=${PERCH_CONTAINERS:-$HOME/.cache/perch-containers}
pod() {
    podman --root "$store/root" --runroot "$store/run" --storage-driver overlay \
        --storage-opt overlay.ignore_chown_errors=true "$@"
}
if [ "$1" = image ]; then
    ctx=$(mktemp -d); trap 'rm -rf "$ctx"' EXIT
    gcc -shared -fPIC -nostdlib -o "$ctx/nochown.so" "$here/scripts/images/nochown.c"
    pod build -t "perch-dev-$2" -f "$here/scripts/images/$2.Containerfile" "$ctx"
    exit
fi
distro=$1; shift
target="$store/target/$distro-$(printf %s "$here" | cksum | cut -d' ' -f1)"
mkdir -p "$target" "$store/cargo-$distro"
pod run --rm --init --pull=never --memory 3g -v "$here:/src" -v "$target:/target" -v "$store/cargo-$distro:/cargo" \
    -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS="${JOBS:-3}" -w /src \
    "localhost/perch-dev-$distro" "$@"
