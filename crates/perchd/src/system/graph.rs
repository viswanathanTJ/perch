//! The processes and their open files as the graphs' own scans see them. Those run for as
//! long as `perchd` does, so they read again only what can have changed since the last one.

use super::hardware::gpu;
use super::netlink::{self, Socket};
use super::procfs::{self, Proc, Stat, Table};
use super::scan::{uptime, Machine};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A process this young may still call `exec`, or be moved to its app's cgroup.
const SETTLED_S: f64 = 60.0;
/// How often every open file is looked at, to find a graphics device opened late:
/// while someone looks at the graphs, and while nobody does.
const ALL_FILES_EVERY: Duration = Duration::from_secs(300);
const ALL_FILES_UNWATCHED: Duration = Duration::from_secs(1800);
/// Bytes of a command line kept between scans. Enough to name anything by.
const COMMAND_KEPT: usize = 4096;

struct Known {
    /// Empty while it is out in a `Scan`'s table.
    proc: Proc,
    /// `(rss, swap)` as `status` gave them: the table's are rewritten with real figures.
    plain: (u64, u64),
    io: Option<(u64, u64)>,
    /// What it was started as will not be read again.
    settled: bool,
}

#[derive(Default)]
pub struct Processes {
    known: HashMap<u32, Known>,
    /// Kernel threads. No app holds one, so they are read only once.
    kernel: HashSet<u32>,
    last_pid: u32,
}

pub struct Scan {
    /// Every process but the kernel's threads.
    pub table: Table,
    /// Bytes read and written by those of the user.
    pub io: HashMap<u32, (u64, u64)>,
    /// Those not there last time.
    pub new: HashSet<u32>,
    /// Those there before that have run, or changed their memory, since.
    pub ran: HashSet<u32>,
}

/// The number given to the latest process.
fn last_pid(loadavg: &str) -> Option<u32> {
    loadavg.split_ascii_whitespace().last()?.parse().ok()
}

/// Whether nothing shows that a process has done anything.
fn quiet(then: &Stat, now: &Stat) -> bool {
    (then.start, then.ticks, then.pages) == (now.start, now.ticks, now.pages)
        && then.comm == now.comm
}

fn shorten(cmdline: &mut Vec<String>) {
    let mut left = COMMAND_KEPT;
    cmdline.retain(|arg| {
        let kept = left > 0;
        left = left.saturating_sub(arg.len());
        kept
    });
}

impl Processes {
    pub fn scan(&mut self, uid: u32) -> Scan {
        let mut buf = String::new();
        procfs::read_into("/proc/loadavg", &mut buf);
        let latest = last_pid(&buf).unwrap_or(0);
        // The numbers have wrapped round, so one seen before may name something else.
        if latest < self.last_pid {
            self.known.clear();
            self.kernel.clear();
        }
        self.last_pid = latest;
        let (up, hz) = (uptime(), Machine::current().hz);

        let mut before = std::mem::take(&mut self.known);
        let mut kernel = HashSet::with_capacity(self.kernel.len());
        let (mut new, mut ran) = (HashSet::new(), HashSet::new());
        for pid in procfs::pids() {
            if self.kernel.contains(&pid) {
                kernel.insert(pid);
                continue;
            }
            let Some(stat) = procfs::stat(pid, &mut buf) else {
                continue;
            };
            if pid == 2 || stat.ppid == 2 {
                kernel.insert(pid);
                continue;
            }
            let old = before
                .remove(&pid)
                .filter(|k| k.proc.stat.start == stat.start);
            let known = match old {
                Some(mut k) if k.settled && quiet(&k.proc.stat, &stat) => {
                    k.proc.stat = stat;
                    k
                }
                old => {
                    let settled = up - stat.start as f64 / hz >= SETTLED_S;
                    let kept = old.as_ref().filter(|k| k.settled);
                    let kept = kept.filter(|k| k.proc.stat.comm == stat.comm);
                    let Some(mut proc) = procfs::numbers(pid, stat, &mut buf) else {
                        continue;
                    };
                    match kept {
                        Some(k) => {
                            proc.cmdline.clone_from(&k.proc.cmdline);
                            proc.exe.clone_from(&k.proc.exe);
                            proc.cgroup.clone_from(&k.proc.cgroup);
                        }
                        None => {
                            proc = procfs::describe(proc, &mut buf);
                            shorten(&mut proc.cmdline);
                        }
                    }
                    match old {
                        Some(_) => ran.insert(pid),
                        None => new.insert(pid),
                    };
                    let io = (proc.uid == uid).then(|| procfs::io(pid, &mut buf));
                    Known {
                        plain: (proc.rss, proc.swap),
                        proc,
                        io: io.flatten(),
                        settled,
                    }
                }
            };
            self.known.insert(pid, known);
        }
        self.kernel = kernel;

        // Lent rather than copied, for the daemon to stay small: see `give_back`.
        let processes = self
            .known
            .iter_mut()
            .map(|(&pid, k)| (pid, std::mem::take(&mut k.proc)));
        let processes: HashMap<_, _> = processes.collect();
        let io = self.known.iter().filter_map(|(&pid, k)| Some((pid, k.io?)));
        Scan {
            table: Table(processes),
            io: io.collect(),
            new,
            ran,
        }
    }

    /// Takes back the processes a scan lent out. Without this they are all read again.
    pub fn give_back(&mut self, table: Table) {
        for (pid, mut proc) in table.0 {
            if let Some(known) = self.known.get_mut(&pid) {
                (proc.rss, proc.swap) = known.plain;
                known.proc = proc;
            }
        }
    }
}

/// Which of our processes holds each TCP socket, kept from one look to the next.
#[derive(Default)]
pub struct OpenFiles {
    /// PID by socket inode.
    holders: HashMap<u32, u32>,
    /// Sockets of ours that no process shows, so they are not searched for again.
    unplaced: HashSet<u32>,
    looked_at_all: Option<Instant>,
}

impl OpenFiles {
    pub fn holder(&self, inode: u32) -> Option<u32> {
        self.holders.get(&inode).copied()
    }

    /// Takes over what a look through every process found.
    pub fn all(&mut self, owners: &HashMap<u32, u32>, sockets: &[Socket]) {
        let held = |s: &Socket| Some((s.inode, *owners.get(&s.inode)?));
        self.holders = sockets.iter().filter_map(held).collect();
        self.unplaced.clear();
        self.looked_at_all = Some(Instant::now());
    }

    /// Places `sockets`, looking only where something can have changed: into new
    /// processes, and while a socket of `uid` has no holder into those that held one
    /// before, then those that ran, then the rest.
    pub fn update(
        &mut self,
        sockets: &[Socket],
        uid: u32,
        scan: &Scan,
        graphics: &Mutex<gpu::Holders>,
        watched: bool,
    ) {
        let mine = scan.table.0.values().filter(|p| p.uid == uid);
        let mut own: Vec<u32> = mine.map(|p| p.pid).collect();
        let mut cards = Vec::new();
        let mut card = |pid: u32, fd: &str, target: &str| {
            if gpu::is_card(target) {
                let dir = Path::new("/proc").join(pid.to_string());
                cards.push((pid, gpu::fdinfo(&dir, fd)));
            }
        };
        let every = match watched {
            true => ALL_FILES_EVERY,
            false => ALL_FILES_UNWATCHED,
        };
        let old = self.looked_at_all.is_none_or(|at| at.elapsed() >= every);
        if old {
            let owners = netlink::owners(own, &mut card);
            self.all(&owners, sockets);
            graphics.lock().unwrap().found(cards);
            return;
        }

        let present: HashSet<u32> = sockets.iter().map(|s| s.inode).collect();
        let former: HashSet<u32> = self.holders.values().copied().collect();
        self.holders
            .retain(|inode, pid| present.contains(inode) && scan.table.0.contains_key(pid));
        self.unplaced.retain(|inode| present.contains(inode));
        let mine = sockets.iter().filter(|s| s.uid == uid);
        let mut unknown: HashSet<u32> = mine
            .map(|s| s.inode)
            .filter(|i| !self.holders.contains_key(i) && !self.unplaced.contains(i))
            .collect();

        // New ones first, as all of them are looked into whatever is missing.
        let tier = |pid: &u32| match () {
            () if scan.new.contains(pid) => 0,
            () if former.contains(pid) => 1,
            () if scan.ran.contains(pid) => 2,
            () => 3,
        };
        own.sort_by_key(|pid| (tier(pid), *pid));
        for pid in own {
            if unknown.is_empty() && !scan.new.contains(&pid) {
                break;
            }
            // Those that have not run since have sent nothing worth a graph.
            if !watched && tier(&pid) == 3 {
                break;
            }
            let holders = &mut self.holders;
            netlink::open_files(
                pid,
                |inode| {
                    if present.contains(&inode) {
                        holders.entry(inode).or_insert(pid);
                        unknown.remove(&inode);
                    }
                },
                &mut card,
            );
        }
        // Not given up on until every process has been asked.
        if watched {
            self.unplaced.extend(unknown);
        }
        graphics.lock().unwrap().add(cards);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_pid_ends_the_load_line() {
        assert_eq!(last_pid("0.52 0.58 0.59 2/1203 48213\n"), Some(48213));
        assert_eq!(last_pid(""), None);
    }

    #[test]
    fn a_process_that_ran_or_moved_memory_is_read_again() {
        let then = Stat {
            comm: "x".into(),
            ticks: 5,
            pages: 100,
            threads: 1,
            ..Stat::default()
        };
        let now = |change: fn(&mut Stat)| {
            let mut now = then.clone();
            change(&mut now);
            quiet(&then, &now)
        };
        assert!(now(|s| s.threads = 2));
        assert!(!now(|s| s.ticks += 1));
        assert!(!now(|s| s.pages -= 1));
        assert!(!now(|s| s.comm = "y".into()));
    }

    #[test]
    fn a_long_command_line_is_cut() {
        let mut cmdline = vec!["a".repeat(4000), "b".repeat(200), "c".to_owned()];
        shorten(&mut cmdline);
        assert_eq!(cmdline.len(), 2);
    }

    /// The same figures as a whole read, for this very process.
    #[test]
    fn the_graphs_see_a_process_as_a_whole_read_does() {
        let uid = Machine::current().uid;
        let me = std::process::id();
        let mut processes = Processes::default();
        let mut first = processes.scan(uid);
        assert!(first.new.contains(&me));
        // As the figures of real memory would leave it.
        first.table.0.get_mut(&me).unwrap().rss = 1;
        processes.give_back(first.table);
        assert!(processes.known[&me].proc.rss > 1);
        let again = processes.scan(uid);
        assert!(!again.new.contains(&me));
        let whole = procfs::read(me, &mut String::new()).unwrap();
        let seen = &again.table.0[&me];
        assert_eq!(
            (
                seen.uid,
                &seen.cmdline,
                &seen.exe,
                &seen.cgroup,
                seen.stat.start
            ),
            (
                whole.uid,
                &whole.cmdline,
                &whole.exe,
                &whole.cgroup,
                whole.stat.start
            ),
        );
        assert!(seen.rss > 0 && again.io.contains_key(&me));
    }

    #[test]
    fn a_socket_opened_since_the_last_look_is_placed() {
        let uid = Machine::current().uid;
        let graphics = Mutex::default();
        let mut processes = Processes::default();
        let mut files = OpenFiles::default();
        files.update(&[], uid, &processes.scan(uid), &graphics, true);
        let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
        let link = std::fs::read_link(format!(
            "/proc/self/fd/{}",
            std::os::fd::AsRawFd::as_raw_fd(&a)
        ))
        .unwrap();
        let inode: u32 = link.to_str().unwrap()["socket:[".len()..]
            .trim_end_matches(']')
            .parse()
            .unwrap();
        // Stands in for a TCP socket the dump would show.
        let socket = Socket {
            inode,
            cookie: 1,
            uid,
            sent: 0,
            received: 0,
        };
        files.update(&[socket], uid, &processes.scan(uid), &graphics, true);
        assert_eq!(files.holder(inode), Some(std::process::id()));
    }
}
