FROM docker.io/library/ubuntu:26.04
COPY nochown.so /opt/nochown.so
RUN echo 'APT::Sandbox::User "root";' > /etc/apt/apt.conf.d/99root && export LD_PRELOAD=/opt/nochown.so DEBIAN_FRONTEND=noninteractive && apt-get update -q && apt-get install -yq --no-install-recommends build-essential pkg-config ca-certificates cargo rustc rust-clippy rustfmt libgtk-4-dev libadwaita-1-dev dbus dbus-x11 xvfb xauth desktop-file-utils appstream dpkg-dev gjs iproute2 procps imagemagick x11-apps fonts-inter adwaita-icon-theme libglib2.0-bin && cargo --version
