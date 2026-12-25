# Perch — brief

Collected from the design conversation (2026-12-16). Everything the owner asked for, the
decisions made so far, and what the mockups show.

## Why

The laptop (14 GB RAM, Ubuntu 26.04, GNOME 50 on Wayland) keeps running out of memory: swap
was 11 GB full. The causes were hard to see: Chrome, chat apps, and **leftover processes
nobody uses** — dev servers still running after their terminal/tmux pane closed (7× `node
src/server.js` for 2 days, ~1.2 GB incl. swap) and idle background CLI sessions. Finding and
stopping them meant hunting PIDs in a terminal.

Goal: see at a glance what uses CPU / RAM / disk / network, spot idle things, and stop them
right there — in an app that itself uses almost no RAM.

## Requirements (owner's words, grouped)

### Language and footprint
- Write it in **Rust**.
- The app must use **little RAM**.

### Top bar
- CPU and RAM usage; **disk** too.
- CPU / RAM can be shown **without text labels** (e.g. tiny ring / bar, with or without %).
- **Internet speed meter**, default **two lines** exactly like the owner's current one:

  ```
  ↓   1.5 K/s
  ↑   3.8 K/s
  ```
  small arrow left, value right-aligned, compact units `K/s` / `M/s`, small light-grey text.
- A **round indicator** whose meaning is customizable (internet health colour, latency,
  bandwidth fill ring, Wi-Fi signal).

### Hover (network meter / ring)
- All apps currently using the internet, with ↓ / ↑ rate.
- **Internet health range** (Good / Fair / Poor) — latency, jitter, packet loss, DNS time,
  route (corporate VPN / direct), Wi-Fi name and signal.

### Click → main window
- A **production app**, generic for any user, modelled on **macOS Activity Monitor**.
- Tabs: **CPU · Memory · Disk · Network**, plus **Idle** ("running but not used — safe to stop").
- No special "Leftovers" or "Claude sessions" tabs; CLI sessions appear as normal processes.
- Sortable table per tab, search, Stop on the selection with confirmation.
- Per-tab footer with a graph and totals (memory pressure; user/system/idle; reads/writes;
  data in/out).
- Idle tab: a "why it is idle" column (terminal closed, no activity for N days) and
  **Stop all idle**.
- Show details clearly: full command, folder, age.

### Customization
- Change the UI: network meter one/two lines, items shown and order, style per item
  (text / icon+text / ring / mini graph / bar / no label), units, decimals.
- Warning thresholds (amber / red), refresh interval, accent, start at login, compact mode.
- Idle rules (min age, idle CPU %, ignore list), confirm-before-stop, protected apps.

### Product quality
- Look like a **ready product to ship**: name, logo, polished spacing, empty states,
  onboarding / About, overview page.

## Decisions so far

| Decision | Choice | Status |
|---|---|---|
| Language | Rust | owner |
| Main window style | Activity Monitor–like tabs incl. Idle | owner |
| Default network look | two lines, arrows left, `K/s` | owner |
| Build approach | tray / top-bar indicator + separate native window | recommended, **not yet confirmed** (see plan) |
| Name | "Perch" (placeholder from the mockup round) | assumption |
| Visual style | libadwaita-like dark theme, Inter + JetBrains Mono, blue accent | assumption |
| Default thresholds | RAM 80/90 %, swap 50/80 %, CPU 80/95 %, disk 85/95 %, latency 80/200 ms | assumption |
| Idle rule | no terminal or window, CPU < 1 %, older than 1 day | assumption |
| Stop | toolbar ✕ on selected rows, red "Sure?" for 3 s, then SIGTERM → SIGKILL after 4 s | assumption |
| Protected (never stoppable) | desktop shell, security software, VPN client, system services, other users' processes | assumption |

## Mockup screens (`design/mockups/`)

| File | Screen |
|---|---|
| `Artboard-i89r.dc.html` | Hero: desktop top bar with the indicator + main window on the **Memory** tab (grouped apps, one expanded, protected rows locked, memory pressure footer) |
| `CpuTab.dc.html` | CPU tab: % CPU, CPU time, threads, idle wake-ups, PID, user; user/system/idle graph |
| `DiskTab.dc.html` | Disk tab: bytes written/read, rates; reads/writes graph, disk used % |
| `NetworkTab.dc.html` | Network tab: receive/send rate, totals, route; data in/out graph, health range |
| `IdleTab.dc.html` | Idle tab: "8 idle processes are holding 1.6 GB", why column, Stop all idle, "Sure? Stop 2", "Stopping…" |
| `IdleEmpty.dc.html` | Empty state: "Nothing idle — nice" |
| `NetHover.dc.html` | Hover popover: per-app bandwidth + health range |
| `TopBarStates.dc.html` | 8 top-bar layouts × normal / warning / critical |
| `Settings.dc.html` | Preferences with every customization option (one/two-line switch is live) |
| `Overview.dc.html` | Product overview: hero shot + 4 feature callouts |
| `About.dc.html` | Logo, name, version |
| `DesignNotes.dc.html` | Notes on keeping it light |

Known differences in the mockups: window/hover units still read MB/s (bar uses K/s); no
latency sparkline on the Network tab; numbers beyond the real examples are placeholders.

## Not wanted
- Electron / webview / anything heavy.
- Flatpak or Snap packaging (native install only).
- A tool that can stop the desktop, security software or VPN by accident.
