# Perch

A small, very light system monitor for the Linux (GNOME) top bar, written in Rust.

- **Top bar**: CPU, RAM, swap, disk, network speed, temperature, battery and a round internet
  health indicator. Each has its own place (left, centre or right), order, icon and name.
- **Hover** CPU, RAM, disk or network: the last five minutes and the apps using the most, each
  with Stop. The network panel adds an internet health range (Good / Fair / Poor) from latency,
  jitter, loss, DNS and route. Temperature and battery show their readings.
- **Click**: a window with an **Overview**, and one screen each for CPU, memory, GPU, disk,
  network, temperature and battery. Graphs cover 5 minutes, 1 hour or 12 hours, in total or by
  app, and are already filled when it opens.
- **Apps and Processes**: sort, search and stop. Apps left running but unused (terminal closed,
  no activity for days) are marked. Desktop, security and VPN programs cannot be stopped.
- **Startup, Installed and Keep awake**: choose what starts at login, see which apps take the
  most space, and stop the computer sleeping for a while.
- **Keyboard**: everything works without a mouse. `Ctrl+K` finds any page, app or setting.
- **Light**: the window does nothing while it is hidden, and Perch asks for a password only if
  you want system processes and drive health.

Works on **Ubuntu** and **Fedora** with GNOME 45 or newer (tested on GNOME 50).
See [docs/install.md](docs/install.md) to install it.

## What's in this folder

| Path | What it is |
|---|---|
| `crates/perchd/` | The background service: reads the system, keeps the graphs' history, finds unused apps, stops processes |
| `crates/perch/` | The GTK4 window |
| `crates/proto/` | The data types and settings they share |
| `extension/` | The GNOME Shell extension: top bar and hover panel |
| `packaging/`, `scripts/` | `.deb` and `.rpm` builds, install checks, test containers |
| `docs/` | Install guide, brief and plan |
| `design/glass/` | The approved design, as a page to click through: open `index.html` |
| `design/` | Earlier mockups and prototypes |

## Known limits

- Per-app network counts your own TCP traffic only, so it needs no root.
- Nothing is called unused until Perch has watched for an hour.
- The health check connects to `1.1.1.1` every 10 seconds. Change or turn it off in Preferences.

## Test

```sh
cargo test -p perchd -p perch-proto          # no GTK needed
extension/tests/run-headless.sh              # a private headless GNOME Shell
extension/tests/real-daemon.sh               # the same with the real service; needs bwrap
scripts/dev.sh image ubuntu                  # once; or: fedora
scripts/dev.sh ubuntu cargo test --workspace
```
