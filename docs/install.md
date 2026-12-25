# Install Perch

Works on Linux with GNOME 45 or newer. The [latest release](https://github.com/viswanathanTJ/perch/releases/latest)
has an `.rpm` for Fedora 44 and 45 and a `.deb` for Ubuntu 26.04. For any other distribution, see
[Install](../README.md#install) in the README.

## Ubuntu

```sh
sudo apt install ./perch_0.2.4-1_amd64.deb
```

## Fedora

```sh
sudo dnf install ./perch-0.2.4-1.fc44.x86_64.rpm
```

## Arch Linux

```sh
curl -LO https://raw.githubusercontent.com/viswanathanTJ/perch/main/packaging/arch/PKGBUILD
makepkg -si
```

## Turn it on

Log out and in once, so GNOME Shell finds the extension. Then open Perch: if the icon
is not in the top bar it offers to turn it on. The same by hand, if you prefer:

```sh
gnome-extensions enable perch@perch.org
```

The background service `perchd` starts by itself the first time it is asked for.

## Upgrade

Install the newer package the same way. It restarts `perchd` for everyone who is
logged in. GNOME Shell keeps the old extension code until you log out and in again.

## System processes and drive health

Perch runs as you. When you ask it for more, it starts `/usr/libexec/perch-admin`
through polkit, which asks for an administrator's password. The helper only reads:
processor power, NVMe drive health, and the memory, disk and network use of other
users' processes. It ends when the window closes. SATA drive health is not read.

## Uninstall

Turn the extension off and stop the service first. To also delete your
settings and Perch's history and logs, run `perchd --purge` before removing the
package.

```sh
gnome-extensions disable perch@perch.org
systemctl --user stop perchd
perchd --purge                 # optional
```

Then `sudo apt remove perch` on Ubuntu, `sudo dnf remove perch` on Fedora, or `sudo pacman -R perch` on Arch.
The package manager never touches your home folder.

## Build the packages yourself

Needs `podman` and `gcc`. Packages are written to `dist/`.

```sh
scripts/dev.sh image ubuntu      # once; or: fedora
scripts/package.sh ubuntu
scripts/check-install.sh ubuntu  # installs, checks and removes it in a throwaway container
scripts/check-upgrade.sh ubuntu perch_0.1.0-1_amd64.deb  # upgrades an older package
```
