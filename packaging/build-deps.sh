#!/bin/sh
# What CI needs in a bare distro container to check, build and package Perch.
set -eu
case $1 in
ubuntu)
    apt-get update -q
    DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends \
        build-essential pkg-config ca-certificates cargo rustc rust-clippy rustfmt \
        libgtk-4-dev libadwaita-1-dev dbus libglib2.0-bin dpkg-dev
    ;;
fedora)
    dnf -y install --setopt=install_weak_deps=False \
        gcc pkgconf-pkg-config cargo rust clippy rustfmt \
        gtk4-devel libadwaita-devel dbus-daemon glib2 rpm-build
    ;;
*) echo "usage: build-deps.sh ubuntu|fedora" >&2; exit 2 ;;
esac
