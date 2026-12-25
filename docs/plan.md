# Perch — draft design and build plan

**Status: approach B with a GTK4/libadwaita window approved by the owner on 2026-12-23.**
Perch must work on both **Ubuntu and Fedora** (GNOME).

Defaults chosen for the build, each easy to change later:

| Question | Default |
|---|---|
| Per-app network | the user's own TCP traffic, no root |
| Name | Perch |
| Health probe | TCP connect to `1.1.1.1:443`; target configurable, can be turned off |
| Desktops | GNOME 45+ only |

Changes to the draft below, made before building:

- **Idle history.** The daemon takes a small CPU sample of the user's own processes every few
  minutes, because "quiet for the last hour" cannot be known from an on-demand scan.
- **Stop** names a process by PID *and* start time and checks both again before SIGKILL, so a
  reused PID is never hit. Protection is enforced in the daemon, not only in the window.
- **Data format.** Each D-Bus call carries one JSON string typed by `crates/proto`.
- **Uninstall** leaves files in home folders alone; `perchd --purge` removes them.

## 1. The constraint that shapes everything

On GNOME, **only a GNOME Shell extension (JavaScript) can draw in the top bar.** A Rust
program can only show a tray icon through the AppIndicator extension, and that has hard
limits: the icon is squashed to a square, the text label is a single line, no custom hover
popover. The owner's two-line meter, rings and hover panel are not possible that way.

So the top bar is a **thin JavaScript extension that only draws**, and **all real work is
Rust**.

## 2. Approaches considered

| | Approach | Trade-off |
|---|---|---|
| A | Rust tray icon only (AppIndicator, numbers drawn into the icon) | One Rust binary, but no two-line meter, no rings, no hover panel. Fails the requirements. |
| **B** | **Rust daemon + thin GNOME extension (draws bar + hover) + Rust native window (click)** | Matches every mockup. Two small parts besides the window. **Recommended.** |
| C | Everything in a GNOME extension (JS), like the reference prototype | Lightest to build, no separate process, but not Rust and heavy work runs inside gnome-shell (a slow scan freezes the desktop). |

B is approved.

## 3. Architecture (approach B)

```
┌──────────── gnome-shell ────────────┐
│ perch@… extension (JS, ~300 lines)  │  draws: two-line net, rings/text, health ring,
│  - subscribes to D-Bus signals      │  hover popover; click → launches `perch`
│  - no /proc reading of its own      │  also reports window→PID map (for Idle rule)
└───────────────▲─────────────────────┘
                │ D-Bus (session bus) org.perch.Monitor1
┌───────────────┴─────────────────────┐
│ perchd (Rust, always running)       │  every 1–2 s: CPU, RAM, swap, disk, net totals,
│  target RSS 3–6 MB                  │  health probes; per-process scan only on demand
│  systemd --user service             │  Stop: SIGTERM → SIGKILL, with safety checks
└───────────────▲─────────────────────┘
                │ D-Bus
┌───────────────┴─────────────────────┐
│ perch (Rust GTK4 + libadwaita)      │  Activity-Monitor window + Settings + About
│  runs only while open, exits on     │  RSS ~30–50 MB while open (GTK4 cost), 0 closed
│  close                              │
└─────────────────────────────────────┘
```

Why the window is a separate process: GTK4 alone costs ~30+ MB. Keeping it out of the
daemon means the always-on part stays ~5 MB, and the window costs nothing when closed.

**(decided: GTK4)** GTK4 + libadwaita (native GNOME look, matches mockups, ~30–50 MB while open) vs a
lighter custom-drawn UI (e.g. iced, smaller but looks less native). Recommend GTK4.

### Crates (proposed)
- `zbus` — D-Bus service (pure Rust, async).
- `procfs` or hand-written `/proc` readers — hand-written keeps the binary and RAM small.
- `netlink-packet-sock-diag` + `netlink-sys` — per-socket traffic for per-app network.
- `gtk4`, `libadwaita` (`relm4` optional) — window.
- `serde` + `toml` — config at `~/.config/perch/config.toml`; daemon watches it (`inotify`).
- `nix` — signals for Stop.

## 4. Data sources

| Metric | Source | Notes |
|---|---|---|
| CPU total | `/proc/stat` | delta of jiffies |
| RAM / swap | `/proc/meminfo` | used = Total − MemAvailable |
| Per-process CPU, RSS, swap, threads, age | `/proc/<pid>/stat`, `status` | scan only when window or hover needs it |
| Disk usage | `statvfs` on mounted filesystems | |
| Disk I/O total | `/proc/diskstats` | |
| Disk I/O per process | `/proc/<pid>/io` | own processes only without root |
| Network total | `/proc/net/dev` | count physical interfaces; skip `lo`, and avoid double-counting VPN tunnels (tunnel traffic also crosses Wi-Fi) |
| Network per app | netlink `sock_diag` (TCP `tcp_info` bytes) + `/proc/<pid>/fd` inode→pid | own processes, TCP only, no root. Full coverage (UDP, other users) needs eBPF / `CAP_NET_ADMIN` — **(open)** offer as optional one-time `sudo` setup? |
| Latency / jitter / loss | timed TCP connects (or unprivileged ICMP "ping socket") to configurable targets every N s | |
| DNS time | timed lookup via the system resolver | |
| Route | presence of the VPN tunnel interface + default route | e.g. `tun0` |
| Wi-Fi name / signal | NetworkManager D-Bus | |
| Windows per PID (Idle rule) | the GNOME extension (only gnome-shell knows windows on Wayland) | |

## 5. Idle detection (the Idle tab)

A process (with its children grouped as one "app") is **idle** when all hold:
- owned by the user, not protected;
- no terminal (its terminal / tmux pane is gone — it was reparented to the user's systemd and
  sits in a `tmux-spawn-*` / `vte-spawn-*` cgroup scope) **or** no window and no terminal;
- average CPU < 1 % over the last hour (rule configurable);
- running longer than 1 day (configurable).

"Why" column text: "terminal closed", "no window, no activity for 2 days", "background
session idle". An earlier prototype
already has working tree-walk / grouping / cgroup logic to port.

## 6. Stop — safety rules
- Only the user's own processes; never PID 1, the desktop shell, session services, security
  software, VPN client, or anything on the protected list.
- Confirm: toolbar button turns red "Sure? Stop N" for 3 s (confirm can be turned off).
- SIGTERM to the whole group, SIGKILL to survivors after 4 s.
- Log every stop to `~/.local/state/perch/actions.log`.

## 7. RAM budget
- `perchd`: no full process scan while nobody looks; small fixed buffers; one thread + async
  D-Bus. Target 3–6 MB RSS. Measured in CI with a test that fails above 10 MB.
- Extension: draws only; no polling of its own.
- `perch` window: exits on close.

## 8. Milestones
0. **Setup** — install Rust (`rustup`, no sudo) and GTK dev packages
   (`sudo apt install libgtk-4-dev libadwaita-1-dev`). Repo, CI (fmt, clippy, tests).
1. **perchd core** — CPU/RAM/swap/disk/net totals, D-Bus API, `perch-cli top` for testing,
   RSS check.
2. **Top bar extension** — two-line net (default), text / ring / no-label CPU & RAM, disk,
   thresholds colours. Click launches the window.
3. **Hover popover** — per-app network (sock_diag), health probes + range.
4. **Window: CPU / Memory / Disk / Network tabs** — tables, sort, search, footers + graphs.
5. **Idle tab + Stop** — idle rules, why column, Stop / Stop all, safety rules, action log.
6. **Settings** — all options from the brief, live preview, config file.
7. **Packaging** — `.deb` for Ubuntu and `.rpm` for Fedora, installing the binaries, the extension, the
   `systemd --user` unit and D-Bus activation.
8. **Polish** — About, overview / README screenshots, empty states, icon.

## 9. Open questions

None blocking. See the defaults at the top.
