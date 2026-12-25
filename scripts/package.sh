#!/bin/sh
# Builds a distro's package into dist/.
#   scripts/package.sh ubuntu|fedora          in that distro's dev container
#   scripts/package.sh --here ubuntu|fedora   already inside one (CI)
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
inside=
if [ "${1:-}" = --here ]; then inside=1; shift; fi
case ${1:-} in
ubuntu | fedora) ;;
*) echo "usage: package.sh [--here] ubuntu|fedora" >&2; exit 2 ;;
esac
if [ -n "$inside" ]; then exec sh "$here/packaging/build.sh" "$1"; fi
exec "$here/scripts/dev.sh" "$1" sh packaging/build.sh "$1"
