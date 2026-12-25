//! "Running but not used". A wrong answer gets someone's work killed, so every doubt
//! counts as not idle.

use super::group::{app_name, is_boundary, is_named, label, shown_name, tree_top, MULTIPLEXERS};
use super::procfs::{self, Proc, Table};
use super::protect::{refusal, Me};
use perch_proto::{App, IdleConfig, IdleReason, ProcId};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// Time between CPU samples.
const EVERY: Duration = Duration::from_secs(300);
/// History needed before anything is called idle.
const SPAN: Duration = Duration::from_secs(3600);
/// Enough samples to still span an hour once the oldest is dropped.
const KEPT: usize = (SPAN.as_secs() / EVERY.as_secs()) as usize + 1;
/// Shortest stretch a CPU share is worked out over.
const MIN_STRETCH: Duration = Duration::from_secs(60);
/// The extension reports windows every minute. Older than this, it has gone away.
const WINDOWS_FRESH: Duration = Duration::from_secs(180);

/// Meant to sit quietly in the background.
const NEVER_IDLE: &[&str] = &[
    "ssh",
    "autossh",
    "sshfs",
    "mosh-server",
    "rclone",
    "docker",
    "podman",
    "conmon",
    "distrobox",
    "toolbox",
    "flatpak",
];

const TERMINAL_SCOPES: &[&str] = &[
    "tmux-spawn-",
    "vte-spawn-",
    "ptyxis-spawn-",
    "kitty-",
    "wezterm-",
    "ghostty-",
    "alacritty-",
];

struct Sample {
    at: Instant,
    ticks: HashMap<ProcId, u64>,
}

/// The PIDs that own a window, as last reported by the GNOME extension.
struct Windows {
    current: HashSet<u32>,
    since: Instant,
    reported: Instant,
}

/// How many times faster than real time the rules run: 1, except in a debug build that a
/// test of a live daemon has told otherwise, as it cannot wait an hour.
struct Pace(f64);

impl Default for Pace {
    fn default() -> Self {
        let told = std::env::var("PERCH_TEST_PACE")
            .ok()
            .filter(|_| cfg!(debug_assertions));
        Pace(told.and_then(|p| p.parse().ok()).unwrap_or(1.0))
    }
}

impl Pace {
    fn of(&self, real: Duration) -> Duration {
        real.div_f64(self.0)
    }
}

#[derive(Default)]
pub struct Watch {
    pace: Pace,
    samples: VecDeque<Sample>,
    windows: Option<Windows>,
    /// When each PID was last seen with a window or a tray icon.
    visible: HashMap<u32, Instant>,
    /// Since when each process has been quiet, however far back that is.
    quiet_since: HashMap<ProcId, Instant>,
}

/// The CPU time of the user's own processes, children they waited for included.
pub fn cpu_ticks(uid: u32) -> HashMap<ProcId, u64> {
    use std::os::unix::fs::MetadataExt;
    let mut buf = String::new();
    let own = |pid: &u32| std::fs::metadata(format!("/proc/{pid}")).is_ok_and(|m| m.uid() == uid);
    procfs::pids()
        .filter(own)
        .filter_map(|pid| {
            let stat = procfs::stat(pid, &mut buf)?;
            Some((
                ProcId {
                    pid,
                    start: stat.start,
                },
                stat.ticks + stat.child_ticks,
            ))
        })
        .collect()
}

impl Watch {
    pub fn sample_due(&self, now: Instant) -> bool {
        self.samples
            .back()
            .is_none_or(|s| now.duration_since(s.at) >= self.pace.of(EVERY))
    }

    /// A process that used more than `busy` ticks a second since the last sample starts over.
    pub fn record(
        &mut self,
        now: Instant,
        ticks: HashMap<ProcId, u64>,
        tray: impl IntoIterator<Item = u32>,
        busy: f64,
    ) {
        let last = self.samples.back();
        let quiet_since = ticks.iter().map(|(&id, &used)| {
            let worked = last.is_some_and(|s| {
                let before = s.ticks.get(&id).copied().unwrap_or(0);
                used.saturating_sub(before) as f64 > busy * now.duration_since(s.at).as_secs_f64()
            });
            let since = self.quiet_since.get(&id).copied().filter(|_| !worked);
            (id, since.unwrap_or(now))
        });
        self.quiet_since = quiet_since.collect();
        self.samples.push_back(Sample { at: now, ticks });
        if self.samples.len() > KEPT {
            self.samples.pop_front();
        }
        let current = self.windows.iter().flat_map(|w| w.current.iter().copied());
        for pid in tray.into_iter().chain(current.collect::<Vec<_>>()) {
            self.visible.insert(pid, now);
        }
        let span = self.pace.of(SPAN);
        self.visible
            .retain(|_, seen| now.duration_since(*seen) < span);
    }

    /// An empty report says nothing: it cannot be told apart from a broken one.
    pub fn set_windows(&mut self, now: Instant, pids: Vec<u32>) {
        let before = self.windows.take();
        // They were on screen until this moment.
        for &pid in before.iter().flat_map(|w| &w.current) {
            self.visible.insert(pid, now);
        }
        if !pids.is_empty() {
            let unbroken = before.filter(|w| now.duration_since(w.reported) < WINDOWS_FRESH);
            let since = unbroken.map_or(now, |w| w.since);
            self.windows = Some(Windows {
                current: pids.into_iter().collect(),
                since,
                reported: now,
            });
        }
    }

    /// How far back the CPU history goes.
    fn span(&self, now: Instant) -> Duration {
        self.samples
            .front()
            .map_or(Duration::ZERO, |s| now.duration_since(s.at))
    }

    /// How long all of `members` have been quiet, as far as anyone watched.
    fn quiet_for(&self, now: Instant, members: &[&Proc]) -> Duration {
        let ids = members.iter().map(|p| ProcId {
            pid: p.pid,
            start: p.stat.start,
        });
        let latest = ids.filter_map(|id| self.quiet_since.get(&id)).max();
        // The judged span is already known to be quiet.
        latest
            .map_or(Duration::ZERO, |&since| now.duration_since(since))
            .max(self.span(now))
    }

    pub fn ready(&self, now: Instant) -> bool {
        self.span(now) >= self.pace.of(SPAN)
    }

    /// How long since any of `members` did anything worth noticing, or `None` while
    /// one has, or has not been watched long enough to say.
    fn idle_for(&self, now: Instant, members: impl Iterator<Item = ProcId>) -> Option<Duration> {
        let mut latest = None;
        for id in members {
            latest = latest.max(Some(*self.quiet_since.get(&id)?));
        }
        Some(now.duration_since(latest?)).filter(|&quiet| quiet >= self.pace.of(EVERY))
    }

    fn has_been_visible(&self, now: Instant, pid: u32) -> bool {
        self.windows
            .as_ref()
            .is_some_and(|w| w.current.contains(&pid))
            || self
                .visible
                .get(&pid)
                .is_some_and(|seen| now.duration_since(*seen) < self.pace.of(SPAN))
    }
}

/// The machine as it is now.
pub struct World<'a> {
    pub table: &'a Table,
    pub now: Instant,
    pub uptime: f64,
    pub hz: f64,
    pub me: Me,
    /// Terminal device numbers whose master side this process holds.
    pub ptys_held: &'a dyn Fn(u32) -> Vec<u32>,
    /// Whether this process has a display library loaded, or cannot be inspected.
    pub graphical: &'a dyn Fn(u32) -> bool,
    /// Desktop file ids of what starts with the session, such as `copyq`.
    pub autostart: &'a [String],
}

#[derive(Debug, PartialEq)]
pub struct Finding {
    pub reason: IdleReason,
    pub idle_for: u64,
    /// The top of the tree first.
    pub members: Vec<u32>,
}

/// Busiest stretch between samples, as a share of one core. `None` when a
/// process old enough to be in a sample is missing from it.
fn peak_cpu(watch: &Watch, world: &World, unit: &[&Proc]) -> Option<f64> {
    let boot = |at: Instant| world.uptime - world.now.duration_since(at).as_secs_f64();
    let now: HashMap<ProcId, u64> = unit
        .iter()
        .map(|p| {
            (
                ProcId {
                    pid: p.pid,
                    start: p.stat.start,
                },
                p.stat.ticks + p.stat.child_ticks,
            )
        })
        .collect();
    let points = watch
        .samples
        .iter()
        .map(|s| (s.at, &s.ticks))
        .chain([(world.now, &now)]);
    let mut peak: f64 = 0.0;
    for ((from, before), (to, after)) in points.clone().zip(points.skip(1)) {
        let mut ticks = 0;
        for &id in now.keys() {
            let born = id.start as f64 / world.hz;
            if born > boot(to) {
                continue;
            }
            let end = *after.get(&id)?;
            let start = match before.get(&id) {
                Some(&start) => start,
                // Born during the stretch, so all its time was spent in it.
                None if born >= boot(from) - 1.0 => 0,
                None => return None,
            };
            ticks += end.saturating_sub(start);
        }
        let shortest = watch.pace.of(MIN_STRETCH);
        let seconds = to.duration_since(from).max(shortest).as_secs_f64();
        peak = peak.max(ticks as f64 / world.hz / seconds * 100.0);
    }
    Some(peak)
}

fn scope(cgroup: &str) -> Option<&str> {
    cgroup.rsplit('/').next()?.strip_suffix(".scope")
}

/// A scope holding an app the user opened. Autostarted programs are meant to run with
/// no window, and Flatpak apps may report PIDs from inside their sandbox.
fn is_app_scope(name: &str, autostart: &[String]) -> bool {
    let name = name.replace("\\x2d", "-");
    (name.starts_with("app-") || name.starts_with("snap."))
        && !name.starts_with("app-flatpak-")
        && !name.contains("autostart")
        && !autostart.iter().any(|id| name.contains(&format!("-{id}-")))
}

pub fn autostart_ids() -> Vec<String> {
    let mut dirs = vec![super::config::config_dir().and_then(|d| Some(d.parent()?.to_path_buf()))];
    let system = std::env::var("XDG_CONFIG_DIRS").unwrap_or_default();
    let system = system
        .split(':')
        .filter(|d| !d.is_empty())
        .chain(["/etc/xdg"]);
    dirs.extend(system.map(|d| Some(d.into())));
    let entries = dirs.into_iter().flatten().flat_map(|d| {
        std::fs::read_dir(d.join("autostart"))
            .into_iter()
            .flatten()
            .flatten()
    });
    entries
        .filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".desktop")?.to_owned()))
        .collect()
}

/// Why the tree under `top` counts as idle, or `None`.
fn reason(
    watch: &Watch,
    world: &World,
    config: &IdleConfig,
    protected: &[String],
    top: &Proc,
    members: &[&Proc],
) -> Option<IdleReason> {
    let table = world.table;
    let parent = table.parent(top);
    let user_systemd =
        |p: &Proc| p.stat.comm == "systemd" && p.uid == world.me.uid && p.stat.ppid == 1;
    let orphaned = top.stat.ppid == 1 || parent.is_some_and(user_systemd);
    let from_shell = parent.is_some_and(|p| is_named(p, "gnome-shell"));
    if !orphaned && !from_shell {
        return None;
    }
    let age = world.uptime - top.stat.start as f64 / world.hz;
    let min_age = Duration::from_secs(u64::from(config.min_age_hours) * 3600);
    if age < watch.pace.of(min_age).as_secs_f64() {
        return None;
    }
    let ids: HashSet<u32> = members.iter().map(|p| p.pid).collect();
    // A tree that runs a terminal or a multiplexer holds other people's sessions.
    if table
        .0
        .values()
        .any(|p| ids.contains(&p.stat.ppid) && is_boundary(p))
    {
        return None;
    }
    let kept_on_purpose = |p: &&Proc| {
        refusal(table, p, world.me, protected).is_some()
            || NEVER_IDLE
                .iter()
                .chain(MULTIPLEXERS)
                .any(|n| is_named(p, n))
            || config.ignore.iter().any(|n| {
                is_named(p, n)
                    || [label(p), app_name(p), shown_name(table, p)]
                        .iter()
                        .any(|shown| shown.eq_ignore_ascii_case(n))
            })
    };
    if members.iter().any(kept_on_purpose) {
        return None;
    }

    // Everything sharing a cgroup with the tree: the pane or the app as a whole.
    let cgroups: HashSet<&str> = members.iter().map(|p| p.cgroup.as_str()).collect();
    let unit: Vec<&Proc> = table
        .0
        .values()
        .filter(|p| ids.contains(&p.pid) || cgroups.contains(p.cgroup.as_str()))
        .collect();
    if unit
        .iter()
        .any(|p| watch.has_been_visible(world.now, p.pid))
    {
        return None;
    }
    let quiet = peak_cpu(watch, world, &unit)? <= config.max_cpu;
    if !quiet {
        return None;
    }

    let windows_known = watch.windows.as_ref().filter(|w| {
        // A tree started after the last report was never looked at.
        world.now.duration_since(w.since) >= watch.pace.of(SPAN)
            && world.now.duration_since(w.reported) < WINDOWS_FRESH
            && age > world.now.duration_since(w.reported).as_secs_f64()
    });
    let name = scope(&top.cgroup)?;
    if orphaned
        && TERMINAL_SCOPES
            .iter()
            .any(|prefix| name.starts_with(prefix))
    {
        let held: HashSet<u32> = members
            .iter()
            .flat_map(|p| (world.ptys_held)(p.pid))
            .collect();
        // A terminal held by anything outside the tree is a pane still open.
        if unit
            .iter()
            .any(|p| p.stat.tty != 0 && !held.contains(&p.stat.tty))
        {
            return None;
        }
        if members.iter().any(|p| p.stat.tty != 0) {
            // It runs its own pseudo-terminal. So does any terminal window.
            windows_known.map(|_| IdleReason::BackgroundSession)
        } else if windows_known.is_none() && members.iter().any(|p| (world.graphical)(p.pid)) {
            None
        } else {
            Some(IdleReason::TerminalClosed)
        }
    } else if is_app_scope(name, world.autostart) {
        windows_known?;
        unit.iter()
            .all(|p| p.stat.tty == 0)
            .then_some(IdleReason::NoWindow)
    } else {
        None
    }
}

pub fn judge(
    watch: &Watch,
    world: &World,
    config: &IdleConfig,
    protected: &[String],
) -> Vec<Finding> {
    if !watch.ready(world.now) {
        return Vec::new();
    }
    let mut trees: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for p in world
        .table
        .0
        .values()
        .filter(|p| !is_boundary(p) && p.pid != 2 && p.stat.ppid != 2)
    {
        trees
            .entry(tree_top(world.table, p).pid)
            .or_default()
            .push(p);
    }
    let findings = trees.into_iter().filter_map(|(top, mut members)| {
        let top = world.table.get(top)?;
        members.sort_by_key(|p| (p.pid != top.pid, std::cmp::Reverse(p.rss + p.swap), p.pid));
        let reason = reason(watch, world, config, protected, top, &members)?;
        let age = (world.uptime - top.stat.start as f64 / world.hz).max(0.0);
        let idle_for = watch
            .quiet_for(world.now, &members)
            .as_secs()
            .min(age as u64);
        Some(Finding {
            reason,
            idle_for,
            members: members.iter().map(|p| p.pid).collect(),
        })
    });
    findings.collect()
}

/// Says of each app what [`judge`] found, and how long the others have been quiet.
/// `busy` is the share of the machine above which an app is in use right now.
pub fn mark(apps: &mut [App], findings: &[Finding], watch: &Watch, now: Instant, busy: f64) {
    for app in apps {
        let found = findings
            .iter()
            .find(|f| app.processes.iter().all(|p| f.members.contains(&p.id.pid)));
        if let Some(found) = found {
            app.unused = Some(found.reason);
            app.idle_for = Some(found.idle_for);
            continue;
        }
        let working = app.processes.iter().map(|p| p.cpu).sum::<f64>() > busy;
        let age = app.processes.first().map_or(0, |root| root.age);
        app.idle_for = watch
            .idle_for(now, app.processes.iter().map(|p| p.id))
            .filter(|_| !working)
            .map(|quiet| quiet.as_secs().min(age));
    }
}

/// `tty-index` of an open `/dev/ptmx`, as the device number `stat` reports for its peer.
fn pty_number(fdinfo: &str) -> Option<u32> {
    const PTS_MAJOR: u32 = 136;
    let index: u32 = fdinfo
        .lines()
        .find_map(|l| l.strip_prefix("tty-index:"))?
        .trim()
        .parse()
        .ok()?;
    Some((index & 0xff) | (PTS_MAJOR << 8) | ((index & !0xff) << 12))
}

pub fn ptys_held(pid: u32) -> Vec<u32> {
    let fds = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .into_iter()
        .flatten()
        .flatten();
    fds.filter(|fd| std::fs::read_link(fd.path()).is_ok_and(|t| t.ends_with("ptmx")))
        .filter_map(|fd| {
            let info =
                std::fs::read_to_string(format!("/proc/{pid}/fdinfo/{}", fd.file_name().to_str()?))
                    .ok()?;
            pty_number(&info)
        })
        .collect()
}

pub fn graphical(pid: u32) -> bool {
    let Ok(maps) = std::fs::read_to_string(format!("/proc/{pid}/maps")) else {
        return true;
    };
    ["libwayland-client", "libX11.so", "libxcb.so"]
        .iter()
        .any(|lib| maps.contains(lib))
}

/// The processes behind the tray icons: an app with one is in use without a window.
pub fn tray_pids() -> Vec<u32> {
    let query = || -> zbus::Result<Vec<u32>> {
        let bus = zbus::blocking::connection::Builder::session()?
            .method_timeout(Duration::from_secs(1))
            .build()?;
        let reply = bus.call_method(
            Some("org.kde.StatusNotifierWatcher"),
            "/StatusNotifierWatcher",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(
                "org.kde.StatusNotifierWatcher",
                "RegisteredStatusNotifierItems",
            ),
        )?;
        let items: zbus::zvariant::OwnedValue = reply.body().deserialize()?;
        let dbus = zbus::blocking::fdo::DBusProxy::new(&bus)?;
        let owner = |item: String| {
            let name = item.split(['/', '@']).next().unwrap_or("").to_owned();
            dbus.get_connection_unix_process_id(name.try_into().ok()?)
                .ok()
        };
        Ok(Vec::<String>::try_from(items)?
            .into_iter()
            .filter_map(owner)
            .collect())
    };
    query().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::procfs::tests::{proc, table};
    use super::*;
    use perch_proto::Process;

    const ME: Me = Me {
        pid: 999_999,
        uid: 1000,
    };
    const HZ: f64 = 100.0;
    /// 1 % of one core, in ticks a second.
    const BUSY: f64 = 1.0;
    const UPTIME: f64 = 1_000_000.0;
    const PANE: &str = "/u/session.slice/tmux-spawn-1.scope";
    const APP: &str = "/u/app.slice/app-gnome-editor-1.scope";
    /// Device numbers of `/dev/pts/1` and `/dev/pts/2`.
    const PTS1: u32 = 34817;
    const PTS2: u32 = 34818;

    fn in_cgroup(mut p: Proc, cgroup: &str) -> Proc {
        p.cgroup = cgroup.into();
        p
    }

    fn on_tty(mut p: Proc, tty: u32) -> Proc {
        p.stat.tty = tty;
        p
    }

    fn server(pid: u32, ppid: u32, cgroup: &str) -> Proc {
        in_cgroup(proc(pid, ppid, "node", &["node", "server.js"]), cgroup)
    }

    /// An hour of samples in which nothing used any CPU.
    fn quiet_hour(table: &Table, start: Instant) -> Watch {
        let mut watch = Watch::default();
        let ticks: HashMap<ProcId, u64> = table
            .0
            .values()
            .map(|p| {
                (
                    ProcId {
                        pid: p.pid,
                        start: p.stat.start,
                    },
                    p.stat.ticks,
                )
            })
            .collect();
        for i in 0..KEPT {
            watch.record(start + EVERY * i as u32, ticks.clone(), [], BUSY);
        }
        watch
    }

    /// The extension's report, once a minute for an hour.
    fn report_windows(watch: &mut Watch, start: Instant, pids: &[u32]) {
        for minute in 0..=60 {
            watch.set_windows(start + Duration::from_secs(60 * minute), pids.to_vec());
        }
    }

    fn base(extra: Vec<Proc>) -> Table {
        let mut procs = vec![
            proc(1, 0, "systemd", &["init"]),
            proc(50, 1, "systemd", &["systemd", "--user"]),
            in_cgroup(
                proc(60, 50, "tmux: server", &["tmux"]),
                "/u/session.slice/kitty-1-0.scope",
            ),
        ];
        procs.extend(extra);
        table(procs)
    }

    fn found_with(
        table: &Table,
        watch: &Watch,
        now: Instant,
        ptys: &[(u32, u32)],
        gui: &[u32],
    ) -> Vec<(u32, IdleReason)> {
        let held = |pid| ptys.iter().filter(|p| p.0 == pid).map(|p| p.1).collect();
        let graphical = |pid| gui.contains(&pid);
        let autostart = ["clip-keeper".to_string()];
        let world = World {
            table,
            now,
            uptime: UPTIME,
            hz: HZ,
            me: ME,
            ptys_held: &held,
            graphical: &graphical,
            autostart: &autostart,
        };
        let mut out: Vec<_> = judge(watch, &world, &IdleConfig::default(), &[])
            .into_iter()
            .map(|f| (f.members[0], f.reason))
            .collect();
        out.sort_by_key(|f| f.0);
        out
    }

    fn found(extra: Vec<Proc>) -> Vec<(u32, IdleReason)> {
        let table = base(extra);
        let start = Instant::now();
        found_with(&table, &quiet_hour(&table, start), start + SPAN, &[], &[])
    }

    #[test]
    fn a_server_whose_pane_is_gone_is_idle() {
        assert_eq!(
            found(vec![server(100, 50, PANE)]),
            [(100, IdleReason::TerminalClosed)]
        );
    }

    #[test]
    fn an_orphaned_shell_is_judged_with_what_it_runs() {
        let shell = in_cgroup(proc(100, 50, "sh", &["sh", "-c", "node server.js"]), PANE);
        assert_eq!(
            found(vec![shell, server(101, 100, PANE)]),
            [(100, IdleReason::TerminalClosed)]
        );
    }

    #[test]
    fn anything_in_a_pane_that_is_still_open_is_not() {
        let shell = on_tty(in_cgroup(proc(90, 60, "fish", &["fish"]), PANE), PTS1);
        assert_eq!(found(vec![shell, server(100, 50, PANE)]), []);
    }

    #[test]
    fn the_multiplexer_and_terminals_are_never_listed() {
        let tmux = in_cgroup(proc(70, 50, "tmux: server", &["tmux"]), PANE);
        let kitty = in_cgroup(proc(71, 50, "kitty", &["kitty"]), PANE);
        let wrapper = in_cgroup(proc(80, 50, "sh", &["sh"]), PANE);
        let inside = in_cgroup(proc(81, 80, "screen", &["screen"]), PANE);
        assert_eq!(found(vec![tmux, kitty, wrapper, inside]), []);
    }

    #[test]
    fn services_protected_ignored_and_tunnels_are_left_alone() {
        let unit = "/u/app.slice/my.service";
        let named = |pid, name: &str| in_cgroup(proc(pid, 50, name, &[name]), PANE);
        assert_eq!(
            found(vec![
                server(100, 50, unit),
                named(101, "ssh-agent"),
                named(102, "postgres"),
                named(103, "ssh")
            ]),
            []
        );
    }

    #[test]
    fn young_or_busy_is_not_idle() {
        let mut young = server(100, 50, PANE);
        young.stat.start = ((UPTIME - 3600.0 * 5.0) * HZ) as u64;
        assert_eq!(found(vec![young]), []);

        let table = base(vec![server(100, 50, PANE)]);
        let start = Instant::now();
        let mut watch = quiet_hour(&table, start);
        // 2 % of one core over one five minute stretch, long ago.
        let id = ProcId {
            pid: 100,
            start: 1000,
        };
        for sample in watch.samples.iter_mut().skip(3) {
            sample.ticks.insert(id, 600);
        }
        let mut busy = table.clone();
        busy.0.get_mut(&100).unwrap().stat.ticks = 600;
        assert_eq!(found_with(&busy, &watch, start + SPAN, &[], &[]), []);
    }

    #[test]
    fn a_process_missing_from_the_history_is_not_idle() {
        let table = base(vec![server(100, 50, PANE)]);
        let start = Instant::now();
        let mut watch = quiet_hour(&table, start);
        watch.samples[4].ticks.remove(&ProcId {
            pid: 100,
            start: 1000,
        });
        assert_eq!(found_with(&table, &watch, start + SPAN, &[], &[]), []);
    }

    #[test]
    fn every_app_says_what_the_idle_list_would() {
        let table = base(vec![server(100, 50, PANE), server(200, 50, APP)]);
        let start = Instant::now();
        let watch = quiet_hour(&table, start);
        let app = |pid: u32, cpu: f64| App {
            processes: vec![Process {
                id: ProcId {
                    pid,
                    start: u64::from(pid) * 10,
                },
                age: 500_000,
                cpu,
                ..Process::default()
            }],
            ..App::default()
        };
        let finding = Finding {
            reason: IdleReason::TerminalClosed,
            idle_for: 7200,
            members: vec![100],
        };
        let mut apps = [app(100, 0.0), app(200, 0.0), app(200, 9.0), app(999, 0.0)];
        mark(&mut apps, &[finding], &watch, start + SPAN, 0.5);
        let said: Vec<_> = apps.iter().map(|a| (a.unused, a.idle_for)).collect();
        assert_eq!(
            said,
            [
                (Some(IdleReason::TerminalClosed), Some(7200)),
                // Quiet since the first sample, but not left behind.
                (None, Some(SPAN.as_secs())),
                // Working right now.
                (None, None),
                // Never watched.
                (None, None),
            ]
        );
    }

    #[test]
    fn nothing_is_idle_before_an_hour_of_history() {
        let table = base(vec![server(100, 50, PANE)]);
        let start = Instant::now();
        let watch = quiet_hour(&table, start);
        assert!(!watch.ready(start + SPAN - Duration::from_secs(1)));
        assert_eq!(
            found_with(
                &table,
                &watch,
                start + SPAN - Duration::from_secs(1),
                &[],
                &[]
            ),
            []
        );
    }

    #[test]
    fn a_graphical_app_from_a_closed_terminal_needs_the_window_list() {
        let table = base(vec![server(100, 50, PANE)]);
        let start = Instant::now();
        let watch = quiet_hour(&table, start);
        assert_eq!(found_with(&table, &watch, start + SPAN, &[], &[100]), []);
    }

    #[test]
    fn a_private_terminal_makes_a_background_session_once_windows_are_known() {
        let host = server(100, 50, PANE);
        let session = on_tty(in_cgroup(proc(101, 100, "tool", &["tool"]), PANE), PTS2);
        let table = base(vec![host, session]);
        let start = Instant::now();
        let mut watch = quiet_hour(&table, start);
        let held = [(100, PTS2)];
        assert_eq!(found_with(&table, &watch, start + SPAN, &held, &[]), []);
        report_windows(&mut watch, start, &[7]);
        assert_eq!(
            found_with(&table, &watch, start + SPAN, &held, &[]),
            [(100, IdleReason::BackgroundSession)]
        );
        // The same terminal held by someone else is an open pane.
        assert_eq!(found_with(&table, &watch, start + SPAN, &[], &[]), []);
    }

    #[test]
    fn no_window_needs_reports_and_no_window_in_the_whole_app() {
        let table = base(vec![server(100, 50, APP), server(101, 50, APP)]);
        let start = Instant::now();
        let mut watch = quiet_hour(&table, start);
        let found = |watch: &Watch| found_with(&table, watch, start + SPAN, &[], &[]);
        assert_eq!(found(&watch), [], "never reported");
        watch.set_windows(start, vec![]);
        assert_eq!(found(&watch), [], "an empty report");
        watch.set_windows(start, vec![7]);
        assert_eq!(found(&watch), [], "the extension has gone away");
        watch.set_windows(start + SPAN, vec![7]);
        assert_eq!(found(&watch), [], "nobody looked in between");
        let mut watch = quiet_hour(&table, start);
        report_windows(&mut watch, start, &[7]);
        assert_eq!(
            found(&watch),
            [(100, IdleReason::NoWindow), (101, IdleReason::NoWindow)]
        );
        watch.set_windows(start + SPAN, vec![101]);
        assert_eq!(found(&watch), [], "a sibling in the same app has a window");
        watch.set_windows(start + SPAN, vec![7]);
        assert_eq!(found(&watch), [], "it had one a moment ago");
    }

    #[test]
    fn autostarted_and_flatpak_apps_are_never_called_windowless() {
        let scopes = [
            "app-gnome-clip\\x2dkeeper-5",
            "app-flatpak-org.x.Chat-6",
            "app-x@autostart-7",
        ];
        let procs = scopes
            .iter()
            .zip(100..)
            .map(|(s, pid)| server(pid, 50, &format!("/u/app.slice/{s}.scope")));
        let table = base(procs.collect());
        let start = Instant::now();
        let mut watch = quiet_hour(&table, start);
        report_windows(&mut watch, start, &[7]);
        assert_eq!(found_with(&table, &watch, start + SPAN, &[], &[]), []);
    }

    #[test]
    fn idle_time_grows_past_the_samples_that_are_kept_and_restarts_after_work() {
        let table = base(vec![server(100, 50, PANE)]);
        let start = Instant::now();
        let id = ProcId {
            pid: 100,
            start: 1000,
        };
        let mut watch = Watch::default();
        let days = 3 * 24 * 12;
        for i in 0..=days {
            watch.record(start + EVERY * i, HashMap::from([(id, 0)]), [], BUSY);
        }
        let members = [&table.0[&100]];
        assert_eq!(watch.samples.len(), KEPT);
        assert_eq!(
            watch.quiet_for(start + EVERY * days, &members),
            EVERY * days
        );

        watch.record(
            start + EVERY * (days + 1),
            HashMap::from([(id, 60_000)]),
            [],
            BUSY,
        );
        assert_eq!(watch.quiet_for(start + EVERY * (days + 1), &members), SPAN);
    }

    #[test]
    fn the_ignore_list_takes_the_names_the_window_shows() {
        let table = base(vec![in_cgroup(proc(100, 50, "code", &["code"]), PANE)]);
        let start = Instant::now();
        let watch = quiet_hour(&table, start);
        let (held, graphical) = (|_| Vec::new(), |_| false);
        let world = World {
            table: &table,
            now: start + SPAN,
            uptime: UPTIME,
            hz: HZ,
            me: ME,
            ptys_held: &held,
            graphical: &graphical,
            autostart: &[],
        };
        assert_eq!(judge(&watch, &world, &IdleConfig::default(), &[]).len(), 1);
        let ignoring = IdleConfig {
            ignore: vec!["VS Code".into()],
            ..IdleConfig::default()
        };
        assert_eq!(judge(&watch, &world, &ignoring, &[]), []);
    }

    #[test]
    fn a_tray_icon_counts_as_being_used() {
        let table = base(vec![server(100, 50, PANE)]);
        let start = Instant::now();
        let mut watch = quiet_hour(&table, start);
        watch.record(start + SPAN, watch.samples[0].ticks.clone(), [100], BUSY);
        assert_eq!(
            found_with(&table, &watch, start + SPAN + EVERY, &[], &[]),
            []
        );
    }

    #[test]
    fn pty_numbers_match_stat() {
        assert_eq!(
            pty_number("pos:\t0\nflags:\t02\ntty-index:\t1\n"),
            Some(PTS1)
        );
        assert_eq!(
            pty_number("tty-index: 257\n"),
            Some((136 << 8) | 1 | (256 << 12))
        );
        assert_eq!(pty_number("pos:\t0\n"), None);
    }
}
