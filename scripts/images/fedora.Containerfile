FROM registry.fedoraproject.org/fedora:44
COPY nochown.so /opt/nochown.so
RUN LD_PRELOAD=/opt/nochown.so dnf -yq install --setopt=install_weak_deps=False gcc pkgconf-pkg-config cargo rust clippy rustfmt gtk4-devel libadwaita-devel dbus-daemon dbus-x11 xorg-x11-server-Xvfb xauth desktop-file-utils appstream rpm-build systemd-rpm-macros gjs iproute procps-ng ImageMagick adwaita-icon-theme rsms-inter-fonts glib2 gnome-shell gnome-extensions-app && gnome-shell --version && cargo --version
