//! The per-process scan, run only while someone is looking. Rates need two readings.

use super::graph::{OpenFiles, Processes};
use super::group::{app_root, label, shown_name};
use super::hardware::gpu;
use super::history;
use super::netlink::{self, Socket};
use super::procfs::{self, Proc, Table};
use super::protect::{refusal, Me};
use super::real_memory::{self, RealMemory, Renew};
use perch_proto::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A reading older than this says nothing about current rates.
const STALE: Duration = Duration::from_secs(10);
/// Callers this close together share one reading.
const FRESH: Duration = Duration::from_secs(1);
const BASELINE: Duration = Duration::from_millis(100);
/// Readings are dropped after this long without a caller.
const UNUSED: Duration = Duration::from_secs(30);
const COMMAND_MAX: usize = 1000;
/// Time spent reading memory figures in a scan that only the graphs will see: while
/// someone looks at them, and while nobody does.
const GRAPH_BUDGET: Duration = Duration::from_millis(20);
const UNWATCHED_BUDGET: Duration = Duration::from_millis(5);
struct Reading {
    at: Instant,
    table: Arc<Table>,
    io: HashMap<u32, (u64, u64)>,
    /// Connected TCP sockets, with the process holding each when it is one of ours.
    sockets: Vec<(Option<u32>, Socket)>,
    gpu: gpu::Usage,
    /// Which of our processes hold each listening socket, as `(pid, port)`.
    listening: Vec<(u32, u16)>,
}

impl Reading {
    /// Only what rates are measured against.
    fn baseline(uid: u32, holders: &Mutex<gpu::Holders>) -> Reading {
        let table = Table::of(procfs::counters);
        let io = own_io(&table, uid);
        let sockets = netlink::tcp_sockets()
            .into_iter()
            .map(|s| (None, s))
            .collect();
        Reading {
            at: Instant::now(),
            table: Arc::new(table),
            io,
            sockets,
            gpu: holders.lock().unwrap().known(),
            listening: Vec::new(),
        }
    }

    /// Everything, read afresh. `files` learns who holds what for the graphs' scans.
    fn take(
        uid: u32,
        memory: &mut RealMemory,
        holders: &Mutex<gpu::Holders>,
        files: &mut OpenFiles,
    ) -> Reading {
        let mut table = Table::read();
        memory.apply(
            &mut table,
            |p| p.uid == uid,
            Renew::Aged(real_memory::BUDGET),
        );
        let io = own_io(&table, uid);
        let own = table.0.values().filter(|p| p.uid == uid).map(|p| p.pid);
        let mut cards = Vec::new();
        let owners = netlink::owners(own.collect(), |pid, fd, target| {
            if gpu::is_card(target) {
                let dir = Path::new("/proc").join(pid.to_string());
                cards.push((pid, gpu::fdinfo(&dir, fd)));
            }
        });
        let gpu = {
            let mut holders = holders.lock().unwrap();
            holders.found(cards);
            holders.known()
        };
        let sockets = netlink::tcp_sockets();
        files.all(&owners, &sockets);
        let sockets = sockets
            .into_iter()
            .map(|s| (owners.get(&s.inode).copied(), s))
            .collect();
        let listening = netlink::listeners()
            .into_iter()
            .filter_map(|(inode, port)| Some((*owners.get(&inode)?, port)))
            .collect();
        Reading {
            at: Instant::now(),
            table: Arc::new(table),
            io,
            sockets,
            gpu,
            listening,
        }
    }

    /// Only the numbers, to measure the next recording against.
    fn numbers(&self) -> Reading {
        let processes = self.table.0.iter().map(|(&pid, p)| {
            let numbers = Proc {
                pid,
                stat: p.stat.clone(),
                uid: p.uid,
                switches: p.switches,
                ..Proc::default()
            };
            (pid, numbers)
        });
        Reading {
            at: self.at,
            table: Arc::new(Table(processes.collect())),
            io: self.io.clone(),
            sockets: self.sockets.clone(),
            gpu: self.gpu.clone(),
            listening: Vec::new(),
        }
    }
}

fn own_io(table: &Table, uid: u32) -> HashMap<u32, (u64, u64)> {
    let mut buf = String::new();
    let own = table.0.values().filter(|p| p.uid == uid);
    own.filter_map(|p| Some((p.pid, procfs::io(p.pid, &mut buf)?)))
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rates {
    pub cpu: f64,
    pub wakeups: f64,
    pub io: Option<ProcIo>,
    pub net: Option<ProcNet>,
    pub gpu: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct Machine {
    pub hz: f64,
    pub cores: f64,
    pub uid: u32,
}

impl Machine {
    pub fn current() -> Machine {
        // SAFETY: sysconf and getuid only read.
        let (hz, cores, uid) = unsafe {
            (
                libc::sysconf(libc::_SC_CLK_TCK),
                libc::sysconf(libc::_SC_NPROCESSORS_ONLN),
                libc::getuid(),
            )
        };
        Machine {
            hz: hz.max(1) as f64,
            cores: cores.max(1) as f64,
            uid,
        }
    }
}

/// What each process did between two readings. `totals` keeps the bytes seen so far.
fn rates(
    then: &Reading,
    now: &Reading,
    machine: Machine,
    totals: &mut HashMap<ProcId, (u64, u64)>,
) -> HashMap<u32, Rates> {
    let seconds = now.at.duration_since(then.at).as_secs_f64().max(0.001);
    let moved = netlink::moved(&then.sockets, &now.sockets);
    let graphics = gpu::per_process(&then.gpu, &now.gpu, now.at.duration_since(then.at));

    let mut alive = HashMap::new();
    let out = now.table.0.values().map(|p| {
        let id = ProcId {
            pid: p.pid,
            start: p.stat.start,
        };
        let old = then
            .table
            .get(p.pid)
            .filter(|o| o.stat.start == p.stat.start);
        let ticks = p.stat.ticks.saturating_sub(old.map_or(0, |o| o.stat.ticks));
        let switches = old.map_or(0, |o| p.switches.saturating_sub(o.switches));
        let io = now.io.get(&p.pid).map(|&(read_total, write_total)| {
            let (read, write) = old
                .and_then(|_| then.io.get(&p.pid))
                .copied()
                .unwrap_or((read_total, write_total));
            let rate = |new: u64, old: u64| new.saturating_sub(old) as f64 / seconds;
            ProcIo {
                read_total,
                write_total,
                read: rate(read_total, read),
                write: rate(write_total, write),
            }
        });
        let net = (p.uid == machine.uid).then(|| {
            let (down, up) = moved.get(&p.pid).copied().unwrap_or_default();
            let total = totals.get(&id).copied().unwrap_or_default();
            let total = (total.0 + down, total.1 + up);
            if total != (0, 0) {
                alive.insert(id, total);
            }
            ProcNet {
                down_total: total.0,
                up_total: total.1,
                down: down as f64 / seconds,
                up: up as f64 / seconds,
            }
        });
        let cpu = (ticks as f64 / machine.hz / seconds / machine.cores * 100.0).min(100.0);
        (
            p.pid,
            Rates {
                cpu,
                wakeups: switches as f64 / seconds,
                io,
                net,
                gpu: graphics.get(&p.pid).copied(),
            },
        )
    });
    let out = out.collect();
    *totals = alive;
    out
}

pub struct Snapshot {
    pub table: Arc<Table>,
    pub rates: HashMap<u32, Rates>,
    /// The TCP ports each of our processes listens on.
    pub ports: HashMap<u32, Vec<u16>>,
}

#[derive(Default)]
pub struct Scanner {
    /// The latest reading, and what was made of it while callers may still share that.
    last: Option<(Reading, Option<Arc<Snapshot>>)>,
    totals: HashMap<ProcId, (u64, u64)>,
    memory: RealMemory,
    processes: Processes,
    files: OpenFiles,
    asked: Option<Instant>,
    /// The numbers the graphs were last given.
    recorded: Option<Reading>,
    history: Arc<Mutex<history::Recorder>>,
    holders: Arc<Mutex<gpu::Holders>>,
}

impl Scanner {
    pub fn new(
        history: Arc<Mutex<history::Recorder>>,
        holders: Arc<Mutex<gpu::Holders>>,
    ) -> Scanner {
        Scanner {
            history,
            holders,
            ..Scanner::default()
        }
    }

    /// Records each app for the graphs, as measured since the last time.
    fn record(&mut self, reading: &Reading, machine: Machine) {
        if let Some(then) = &self.recorded {
            if reading.at.duration_since(then.at) < FRESH {
                return;
            }
            let rates = rates(then, reading, machine, &mut HashMap::new());
            let samples = samples(&reading.table, &rates);
            let now = history::boot_ms();
            self.history.lock().unwrap().record_apps(now, samples);
        }
        self.recorded = Some(reading.numbers());
    }

    /// A scan for the graphs alone, for when nobody has asked in a while. It leaves
    /// alone what callers are measured against.
    pub fn sample(&mut self, watched: bool) {
        let machine = Machine::current();
        let mut scan = self.processes.scan(machine.uid);
        let own = |p: &Proc| p.uid == machine.uid;
        let budget = match watched {
            true => GRAPH_BUDGET,
            false => UNWATCHED_BUDGET,
        };
        self.memory
            .apply(&mut scan.table, own, Renew::Moved(budget));
        let sockets = netlink::tcp_sockets();
        self.files
            .update(&sockets, machine.uid, &scan, &self.holders, watched);
        let reading = Reading {
            at: Instant::now(),
            sockets: sockets
                .into_iter()
                .map(|s| (self.files.holder(s.inode), s))
                .collect(),
            table: Arc::new(scan.table),
            io: scan.io,
            gpu: self.holders.lock().unwrap().known(),
            listening: Vec::new(),
        };
        self.record(&reading, machine);
        if let Some(table) = Arc::into_inner(reading.table) {
            self.processes.give_back(table);
        }
    }

    pub fn snapshot(&mut self) -> Arc<Snapshot> {
        self.asked = Some(Instant::now());
        // Callers' scans feed the graphs, so what those kept would only be held twice.
        self.processes = Processes::default();
        if let Some((reading, Some(snapshot))) = &self.last {
            if reading.at.elapsed() < FRESH {
                return snapshot.clone();
            }
        }
        let machine = Machine::current();
        let then = match self.last.take() {
            Some((reading, _)) if reading.at.elapsed() < STALE => reading,
            _ => {
                let baseline = Reading::baseline(machine.uid, &self.holders);
                std::thread::sleep(BASELINE);
                baseline
            }
        };
        let now = Reading::take(
            machine.uid,
            &mut self.memory,
            &self.holders,
            &mut self.files,
        );
        self.record(&now, machine);
        let rates = rates(&then, &now, machine, &mut self.totals);
        let mut ports: HashMap<u32, Vec<u16>> = HashMap::new();
        for &(pid, port) in &now.listening {
            ports.entry(pid).or_default().push(port);
        }
        let snapshot = Arc::new(Snapshot {
            table: now.table.clone(),
            rates,
            ports,
        });
        self.last = Some((now, Some(snapshot.clone())));
        snapshot
    }

    /// Frees what no caller can be given any more, and the readings once nobody has
    /// asked for a while. The memory figures stay, as the graphs go on using them.
    pub fn expire(&mut self) -> bool {
        if self.asked.is_none_or(|at| at.elapsed() >= UNUSED) {
            return self.last.take().is_some();
        }
        match &mut self.last {
            Some((reading, snapshot)) if reading.at.elapsed() >= FRESH => {
                let was_held = snapshot.take().is_some();
                if was_held {
                    *reading = reading.numbers();
                }
                was_held
            }
            _ => false,
        }
    }
}

/// Turns process rows into the wire type, looking each user name up once.
struct Describe<'a> {
    snapshot: &'a Snapshot,
    machine: Machine,
    uptime: f64,
    users: HashMap<u32, String>,
}

fn user_name(uid: u32) -> String {
    let mut buf = [0 as libc::c_char; 1024];
    // SAFETY: `getpwuid_r` writes into `entry` and `buf`, whose size it is given.
    unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let mut found = std::ptr::null_mut();
        libc::getpwuid_r(uid, &mut entry, buf.as_mut_ptr(), buf.len(), &mut found);
        if found.is_null() {
            return uid.to_string();
        }
        std::ffi::CStr::from_ptr(entry.pw_name)
            .to_string_lossy()
            .into_owned()
    }
}

fn command(p: &Proc) -> String {
    let mut text = p.cmdline.join(" ");
    if text.is_empty() {
        text = p.stat.comm.clone();
    }
    if let Some((end, _)) = text.char_indices().nth(COMMAND_MAX) {
        text.truncate(end);
    }
    text
}

impl Describe<'_> {
    fn process(&mut self, p: &Proc) -> Process {
        let rates = self.snapshot.rates.get(&p.pid).copied().unwrap_or_default();
        Process {
            id: ProcId {
                pid: p.pid,
                start: p.stat.start,
            },
            ppid: p.stat.ppid,
            name: label(p),
            command: command(p),
            cwd: (p.uid == self.machine.uid)
                .then(|| procfs::cwd(p.pid))
                .flatten(),
            user: self
                .users
                .entry(p.uid)
                .or_insert_with(|| user_name(p.uid))
                .clone(),
            age: (self.uptime - p.stat.start as f64 / self.machine.hz).max(0.0) as u64,
            cpu: rates.cpu,
            cpu_time: (p.stat.ticks as f64 / self.machine.hz) as u64,
            threads: p.stat.threads,
            wakeups: rates.wakeups,
            rss: p.rss,
            swap: p.swap,
            io: rates.io,
            net: rates.net,
            gpu: rates.gpu,
        }
    }
}

pub fn uptime() -> f64 {
    let text = std::fs::read_to_string("/proc/uptime").unwrap_or_default();
    text.split_ascii_whitespace()
        .next()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0)
}

/// Processes with a memory footprint, keyed by the root of their app. Kernel threads
/// and zombies have none.
fn by_root(table: &Table) -> HashMap<u32, Vec<&Proc>> {
    let mut apps: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for p in table.0.values().filter(|p| p.rss + p.swap > 0) {
        apps.entry(app_root(table, p).pid).or_default().push(p);
    }
    for (&root, members) in &mut apps {
        members.sort_by_key(|p| (p.pid != root, std::cmp::Reverse(p.rss + p.swap), p.pid));
    }
    apps
}

/// Each running app as the graphs keep it.
fn samples(table: &Table, rates: &HashMap<u32, Rates>) -> Vec<history::AppSample> {
    let of = |p: &&Proc| rates.get(&p.pid).copied().unwrap_or_default();
    let sample = |(root, members): (u32, Vec<&Proc>)| {
        let root = table.get(root)?;
        let sum = |value: &dyn Fn(&&Proc) -> f64| members.iter().map(value).sum::<f64>() as f32;
        Some(history::AppSample {
            id: ProcId {
                pid: root.pid,
                start: root.stat.start,
            },
            name: shown_name(table, root),
            values: [
                sum(&|p| of(p).cpu),
                sum(&|p| (p.rss + p.swap) as f64),
                sum(&|p| of(p).gpu.unwrap_or(0.0)),
                sum(&|p| of(p).io.map_or(0.0, |io| io.read + io.write)),
                sum(&|p| of(p).net.map_or(0.0, |net| net.down + net.up)),
            ],
        })
    };
    by_root(table).into_iter().filter_map(sample).collect()
}

/// The TCP ports any of `members` listens on, lowest first.
fn ports(snapshot: &Snapshot, members: &[&Proc]) -> Vec<u16> {
    let each = members.iter().filter_map(|p| snapshot.ports.get(&p.pid));
    let mut ports: Vec<u16> = each.flatten().copied().collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

/// The app made of `members`, root first.
pub fn app(snapshot: &Snapshot, name: String, members: &[&Proc], protected: &[String]) -> App {
    let mut describe = Describe {
        snapshot,
        machine: Machine::current(),
        uptime: uptime(),
        users: HashMap::new(),
    };
    let root = members.first();
    App {
        name,
        protected: root
            .and_then(|r| refusal(&snapshot.table, r, Me::current(), protected))
            .map(str::to_owned),
        processes: members.iter().map(|p| describe.process(p)).collect(),
        ports: ports(snapshot, members),
        ..App::default()
    }
}

pub fn apps(snapshot: &Snapshot, protected: &[String]) -> AppList {
    let table = &snapshot.table;
    let mut describe = Describe {
        snapshot,
        machine: Machine::current(),
        uptime: uptime(),
        users: HashMap::new(),
    };
    let me = Me::current();
    let mut apps: Vec<(u64, App)> = by_root(table)
        .into_iter()
        .filter_map(|(root, members)| {
            let root = table.get(root)?;
            let memory = members.iter().map(|p| p.rss + p.swap).sum();
            let app = App {
                name: shown_name(table, root),
                protected: refusal(table, root, me, protected).map(str::to_owned),
                processes: members.iter().map(|p| describe.process(p)).collect(),
                ports: ports(snapshot, &members),
                ..App::default()
            };
            Some((memory, app))
        })
        .collect();
    apps.sort_by_key(|(memory, _)| std::cmp::Reverse(*memory));
    AppList {
        apps: apps.into_iter().map(|(_, app)| app).collect(),
    }
}

/// Apps with traffic right now, merged by name, busiest first.
pub fn net_apps(snapshot: &Snapshot) -> NetApps {
    let mut by_name: HashMap<String, (f64, f64)> = HashMap::new();
    for p in snapshot.table.0.values() {
        let Some(net) = snapshot.rates.get(&p.pid).and_then(|r| r.net) else {
            continue;
        };
        if net.down + net.up > 0.0 {
            let sum = by_name
                .entry(shown_name(&snapshot.table, app_root(&snapshot.table, p)))
                .or_default();
            sum.0 += net.down;
            sum.1 += net.up;
        }
    }
    let mut apps: Vec<NetApp> = by_name
        .into_iter()
        .map(|(name, (down, up))| NetApp { name, down, up })
        .collect();
    apps.sort_by(|a, b| (b.down + b.up).total_cmp(&(a.down + a.up)));
    NetApps { apps }
}

#[cfg(test)]
mod tests {
    use super::super::procfs::tests::{proc, table};
    use super::*;

    const MACHINE: Machine = Machine {
        hz: 100.0,
        cores: 4.0,
        uid: 1000,
    };

    fn reading(at: Instant, ticks: u64, sockets: &[(u32, u32, u64, u64)]) -> Reading {
        let mut p = proc(5, 1, "curl", &["curl"]);
        p.stat.ticks = ticks;
        let sockets = sockets
            .iter()
            .map(|&(pid, inode, sent, received)| {
                (
                    Some(pid),
                    Socket {
                        inode,
                        cookie: u64::from(inode),
                        uid: 1000,
                        sent,
                        received,
                    },
                )
            })
            .collect();
        Reading {
            at,
            table: Arc::new(table([p])),
            io: HashMap::from([(5, (ticks * 10, 0))]),
            sockets,
            gpu: Default::default(),
            listening: Vec::new(),
        }
    }

    #[test]
    fn rates_are_per_second_and_share_of_the_machine() {
        let start = Instant::now();
        let then = reading(start, 100, &[(5, 1, 100, 1000)]);
        // Socket 1 moved on, socket 2 is new, and socket 3's counters went backwards.
        let now = reading(
            start + Duration::from_secs(2),
            300,
            &[(5, 1, 300, 5000), (5, 2, 50, 60)],
        );
        let mut totals = HashMap::new();
        let r = rates(&then, &now, MACHINE, &mut totals)[&5];
        assert_eq!(r.cpu, 25.0);
        assert_eq!(r.io.unwrap().read, 1000.0);
        assert_eq!(
            r.net.unwrap(),
            ProcNet {
                down_total: 4060,
                up_total: 250,
                down: 2030.0,
                up: 125.0
            }
        );

        let later = reading(start + Duration::from_secs(3), 300, &[(5, 1, 0, 0)]);
        let r = rates(&now, &later, MACHINE, &mut totals)[&5];
        assert_eq!(
            (r.cpu, r.net.unwrap().down, r.net.unwrap().down_total),
            (0.0, 0.0, 4060)
        );
    }

    #[test]
    fn the_graphs_get_each_app_as_one() {
        let start = Instant::now();
        let then = reading(start, 100, &[(5, 1, 100, 1000)]);
        let now = reading(start + Duration::from_secs(2), 300, &[(5, 1, 300, 5000)]);
        let rates = rates(&then.numbers(), &now, MACHINE, &mut HashMap::new());
        let samples = samples(&now.table, &rates);
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].name, "curl");
        let memory = now.table.0[&5].rss as f32;
        assert_eq!(samples[0].values, [25.0, memory, 0.0, 1000.0, 2100.0]);
    }

    #[test]
    fn the_root_leads_its_app() {
        let mut big = proc(12, 11, "renderer", &["renderer"]);
        big.rss = 1 << 30;
        let mut kernel = proc(13, 2, "kworker", &[]);
        kernel.rss = 0;
        let t = table([
            proc(10, 1, "systemd", &[]),
            proc(11, 10, "browser", &["browser"]),
            big,
            kernel,
        ]);
        let apps = by_root(&t);
        assert_eq!(
            apps[&11].iter().map(|p| p.pid).collect::<Vec<_>>(),
            [11, 12]
        );
        assert!(!apps.values().flatten().any(|p| p.pid == 13));
    }
}
