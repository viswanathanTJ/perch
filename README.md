<p align="center"><img src="crates/perch/data/icons/hicolor/scalable/apps/org.perch.Perch.svg" width="96" alt=""></p>
<h1 align="center">Perch</h1>
<p align="center"><b>PC slow, and no idea why? Look up, hover, stop it.</b><br>
A feather-light, blazing-fast system monitor for Linux that lives in your GNOME top bar. Written in Rust.</p>
<p align="center">
<a href="https://github.com/viswanathanTJ/perch/releases/latest"><b>Download</b></a> ·
<a href="#install">Install</a> ·
<a href="#features">Features</a> ·
<a href="#for-developers">For developers</a>
</p>

<p align="center"><a href="docs/media/perch.mp4"><img src="docs/media/perch.webp" width="860" alt="Perch in 24 seconds: a slow PC and a task manager that will not respond, then Perch: CPU is at 97% in the top bar, hovering shows the app behind it, and Stop brings it back to 13%"></a><br>
<sub>Click for the full video, with sound. Every picture here is the real app with made-up data.</sub></p>

## Why I built it

My PC would slow down and I had no idea why. The usual advice is to open a task manager, but on a struggling
computer that is slow too. Then you still have to find the right process and work out how to stop it.

I wanted the answer to be on screen already:

1. **Look up.** CPU, memory, temperature and network speed are always in the top bar. CPU and memory turn red when they run high.
2. **Hover.** See which app is causing it.
3. **Stop it.** One press, and one more to confirm. No terminal, no hunting for process IDs.

Nothing heavy runs without you knowing. That includes the apps you forgot: on one laptop with 11 GB of swap in use,
a big part of it was development servers still running days after their terminals had been closed.

A monitor that slows the computer down would defeat the purpose, so Perch is written in **Rust** and built to use
next to nothing:

| The always-on service | Measured |
|---|---|
| Memory | **under 10 MB** (8 MB on a busy desktop) |
| CPU, with the top bar showing | **under 0.2% of one core** |
| Answering the top bar | **about 1 ms** |
| Scanning over 500 processes, only when you ask | **about 0.15 s** |
| Size on disk | **2.3 MB** |

The full window is a separate program that costs nothing until you open it. While it is open it lists every process
every two seconds, so expect more: about 5% of one core for the service and 320 MB of memory for the window on the
same computer. Close it and that is gone.

<sub>Perch 0.2.4 on Fedora 45 with 24 threads and an NVIDIA graphics card. CI fails if the service reaches 10 MB of memory or 0.3% of a core.</sub>

## Features

### In the top bar

<img src="docs/media/bar-styles.webp" width="560" alt="Seven top bar layouts: icons, names, rings with numbers, rings alone, bars, small graphs, and everything at once">

- CPU, memory, swap, disk, network speed, temperature, battery and an internet health ring.
- Show each one as a number, ring, bar or small graph, with or without its icon and name.
- Place each one on the left, in the centre or on the right, in any order.
- Numbers turn amber, then red, at limits you set.

### Hover to see why, and stop it

<img src="docs/media/stop.webp" width="560" alt="The CPU panel: Android Emulator is using 84%, and its Stop button asks Sure?">

- The last five minutes and the apps using the most, each with its own **Stop** button.
- Stop asks **Sure?** first. It asks the app to close, and forces it only if it is still there after 4 seconds.
- Desktop, security and VPN programs are locked, so you cannot stop them by accident.
- The network panel shows speed by app, and rates your connection Good, Fair or Poor.

<img src="docs/media/panel-network.webp" width="700" alt="The network panel: speed by app beside internet health with latency, jitter, packet loss and DNS time">

### Click for the full window

<img src="docs/media/window-overview.webp" width="860" alt="The Overview page: a plain-language summary and graphs for CPU, memory, GPU and disk">

- **Overview** says in plain words how the computer is doing. You choose and arrange its cards.
- **CPU, Memory, GPU, Disk, Network, Temperature and Battery** each have a page, with graphs over 5 minutes, 1 hour
  or 12 hours, in total or by app. They are already filled in when you open the window.
- **Apps and Processes** can be sorted, searched and stopped.
- **Startup** controls what runs at login. **Installed** shows which apps take the most space.
- **Keep awake** stops the computer from sleeping for a while.
- **Ctrl+K** finds any page, app or setting. Everything works from the keyboard.

### It finds what you forgot

<img src="docs/media/window-apps.webp" width="860" alt="The Apps page: node server.js is marked Unused after 2 days and still holds 1.2 GB">

Apps left running after their terminal closed, with no activity for a day or more, are marked **Unused**, with the
memory they still hold.

<details>
<summary><b>More pictures</b>: CPU, memory, network, preferences</summary>

<img src="docs/media/window-cpu.webp" width="860" alt="The CPU page: total, stacked by app, and each thread">
<img src="docs/media/window-memory.webp" width="860" alt="The Memory page: used and cached memory, by app, and the memory modules">
<img src="docs/media/window-network.webp" width="860" alt="The Network page: speed, use by app, internet health and connection details">
<img src="docs/media/panel-memory.webp" width="420" alt="The memory panel: apps by memory, each with Stop">
<img src="docs/media/preferences.webp" width="700" alt="Preferences: show, icon, name, style, position and order for each top bar item">

</details>

## Install

Perch works on Linux with **GNOME 45 or newer**, whichever distribution you use. GNOME is needed because the top bar
icons are a GNOME extension. The `.rpm` and `.deb` are for 64-bit Intel and AMD computers.

**Fedora** 44 and 45

```sh
sudo dnf install https://github.com/viswanathanTJ/perch/releases/download/v0.2.4/perch-0.2.4-1.fc44.x86_64.rpm
```

**Ubuntu** 26.04

```sh
curl -LO https://github.com/viswanathanTJ/perch/releases/download/v0.2.4/perch_0.2.4-1_amd64.deb
sudo apt install ./perch_0.2.4-1_amd64.deb
```

**Arch Linux**, and distributions based on it

```sh
curl -LO https://raw.githubusercontent.com/viswanathanTJ/perch/main/packaging/arch/PKGBUILD
makepkg -si
```

**Any other distribution**

You need Rust, and the development files for GTK 4 and libadwaita 1.5 or newer.

```sh
git clone --branch v0.2.4 https://github.com/viswanathanTJ/perch
cd perch
cargo build --release --locked
sudo sh packaging/stage.sh /
```

### Set it up

1. **Log out and back in.** GNOME only looks for new extensions when you log in.
2. **Turn on the top bar icons:**

   ```sh
   gnome-extensions enable perch@perch.org
   ```

   Or open **Perch** from the app grid, which offers to do it for you.
3. **Make it yours.** Click the icons to open the window, then press `Ctrl+,` for Preferences.

The background service starts by itself. You do not need `sudo` again: Perch runs as you, and asks for a password only
if you want to see system processes and drive health.

### Everyday use

| To | Do this |
|---|---|
| See what is using the CPU, memory, disk or network | Hover its icon |
| Stop an app | Press **Stop**, then **Sure?** |
| Open the window | Click any icon |
| Find a page, app or setting | `Ctrl+K` |
| Filter the list of apps | `Ctrl+F` or `/` |
| Stop the selected app | `Delete`, twice |
| See every shortcut | `Ctrl+?` |

### Settings file

Preferences covers most people. The same settings are in `~/.config/perch/config.toml`, and changes apply when you
save the file:

```toml
refresh_secs = 2
confirm_stop = true
protected = ["my-backup-tool"]    # never offer Stop for these

[limits.cpu]
amber = 80.0
red = 95.0

[idle]
min_age_hours = 24                # how old before an app can count as unused
ignore = ["postgres", "dockerd"]  # never call these unused

[probe]
enabled = true                    # false turns off the internet health check
```

### Upgrade or remove

To upgrade, install the newer package the same way, then log out and in. To remove Perch:

```sh
gnome-extensions disable perch@perch.org
systemctl --user stop perchd
perchd --purge              # optional: also deletes your settings, history and logs
sudo dnf remove perch       # Ubuntu: sudo apt remove perch   Arch: sudo pacman -R perch
```

If you installed it with `stage.sh`, run this in the same folder instead of the last line:

```sh
files=$(mktemp -d) && sh packaging/stage.sh "$files"
(cd "$files" && find . -type f -printf '/%P\0') | sudo xargs -0 rm -f
```

### If something is wrong

| Problem | Try |
|---|---|
| No icons after installing | Log out and in, then run `gnome-extensions enable perch@perch.org` |
| `Extension does not exist` | GNOME has not seen it yet: log out and in |
| Icons show no numbers | `systemctl --user status perchd`, then `journalctl --user -u perchd` |
| No **Stop** on an app, only a lock | It belongs to the desktop, security software or a VPN, or is in your `protected` list |
| Nothing is ever marked Unused | Perch has to watch for an hour first |

### Privacy and limits

- Nothing about you or your computer is sent anywhere. The only traffic Perch makes is the health check: a connection
  to `1.1.1.1` and a name lookup every 10 seconds. You can change or turn it off.
- Every stop is written to `~/.local/state/perch/actions.log` on your computer.
- Network use by app counts your own TCP traffic only, so it needs no administrator rights.
- SATA drive health is not read; NVMe is.
- **Installed** shows package sizes for RPM, Deb, Snap and Flatpak, but not yet for Arch packages.

## For developers

### How it fits together

```
 GNOME Shell                       perchd (Rust)                      perch (Rust, GTK 4)
 extension, JavaScript   D-Bus     background service       D-Bus     window
 draws the bar and     <------->   reads /proc and /sys,  <------->   runs only while open
 the hover panels                  keeps history, stops apps
                                                                      perch-admin: optional,
                                                                      read-only, through polkit
```

Only an extension can draw in GNOME's top bar, so that part is JavaScript and does nothing but draw. All measuring
and stopping happens in Rust, outside the desktop's own process, so a slow scan can never freeze your screen.

| Path | What it is |
|---|---|
| `crates/perchd/` | The background service, and `perch-admin` |
| `crates/perch/` | The GTK 4 and libadwaita window |
| `crates/proto/` | Data types and settings that both share |
| `extension/` | The GNOME Shell extension and its tests |
| `packaging/`, `scripts/` | `.rpm`, `.deb` and Arch packages, install checks, development containers |
| `docs/` | [Install guide](docs/install.md), [brief](docs/brief.md) and [plan](docs/plan.md) |
| `design/` | The approved design (open `design/glass/index.html`) and earlier mockups |

### Set up

```sh
git clone https://github.com/viswanathanTJ/perch
cd perch
sudo sh packaging/build-deps.sh fedora    # or: ubuntu
cargo build --workspace
```

To keep your system clean, use a container instead. It needs `podman` and `gcc`:

```sh
scripts/dev.sh image fedora               # once; or: ubuntu
scripts/dev.sh fedora cargo build --workspace
```

### Run it without installing

`--mock` serves sample data and never touches a real process. A private D-Bus session keeps it apart from an installed
Perch:

```sh
dbus-run-session -- sh -c 'target/debug/perchd --mock & sleep 1; target/debug/perch; kill %1'
```

### Test

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
dbus-run-session -- cargo test --workspace --locked

extension/tests/run-headless.sh           # the extension, in private headless GNOME Shells
extension/tests/real-daemon.sh            # the same with the real service; needs bwrap
scripts/dev.sh ubuntu crates/perch/tests/shots.sh   # every page of the window

cargo build --release -p perchd
sh packaging/rss-check.sh target/release/perchd     # memory limit
sh packaging/idle-check.sh target/release/perchd    # CPU limit, about 80 s
```

`cargo test -p perchd -p perch-proto` needs no GTK. The headless tests use the GNOME version you have installed; 0.2.4
passes on GNOME 51. None of them touch your running desktop.

### Build the packages

Packages are written to `dist/`.

```sh
scripts/package.sh --here fedora          # on this computer, for the system it runs
scripts/package.sh fedora                 # or in the container; also: ubuntu

scripts/check-install.sh fedora           # installs, checks and removes it in a clean container
sudo dnf install ./dist/perch-*.rpm       # Ubuntu: sudo apt install ./dist/perch_*.deb
```

### Make a release

1. Set the new version in `Cargo.toml` under `[workspace.package]`, then run `cargo check -p perchd` to update
   `Cargo.lock`.
2. Add a `<release>` entry to `crates/perch/data/org.perch.Perch.metainfo.xml`.
3. Update the file names in this README and in `docs/install.md`.
4. Run the headless extension tests. CI does not run them.
5. Push, and wait for CI. It tests, builds both packages, and installs each in a clean container.
6. Publish the packages CI built. It keeps them for one day:

```sh
run=$(gh run list --branch main --workflow ci --limit 1 --json databaseId --jq '.[0].databaseId')
gh run watch "$run" --exit-status
gh run download "$run" --dir dist/release
gh release create v0.2.4 dist/release/*/perch* --target main --title "Perch 0.2.4" --notes-file notes.md
```

7. Set the new `pkgver` in `packaging/arch/PKGBUILD`, and its checksum with `updpkgsums`. It builds from the release,
   so this comes last.

## License

[GPL-3.0-or-later](packaging/COPYING)
