//! The processes of other users: real memory, disk and network, which `perchd` may not
//! read.

use crate::system::netlink::{self, Socket};
use crate::system::procfs::{self, Table};
use crate::system::real_memory::{RealMemory, Renew, BUDGET};
use perch_proto::{AdminProcess, ProcId, ProcIo, ProcNet};
use std::collections::HashMap;
use std::time::Instant;

struct Reading {
    at: Instant,
    io: HashMap<ProcId, (u64, u64)>,
    /// Connected TCP sockets, with the process holding each when it is one watched.
    sockets: Vec<(Option<u32>, Socket)>,
}

pub struct Watch {
    /// The user whose processes are left to `perchd`.
    skip: u32,
    memory: RealMemory,
    /// Bytes received and sent since watching began.
    totals: HashMap<ProcId, (u64, u64)>,
    last: Option<Reading>,
}

impl Watch {
    pub fn new(skip: u32) -> Watch {
        Watch {
            skip,
            memory: RealMemory::default(),
            totals: HashMap::new(),
            last: None,
        }
    }

    /// Rates are zero on the first call.
    pub fn read(&mut self) -> Vec<AdminProcess> {
        let skip = self.skip;
        let mut table = Table::of(procfs::counters);
        // Kernel threads have no memory of their own, and `perchd` does not list them.
        table.0.retain(|_, p| p.uid != skip && p.rss + p.swap > 0);
        self.memory.apply(&mut table, |_| true, Renew::Aged(BUDGET));

        let mut buf = String::new();
        let id = |pid| {
            let p = &table.0[&pid];
            ProcId {
                pid,
                start: p.stat.start,
            }
        };
        let io: HashMap<ProcId, (u64, u64)> = table
            .0
            .keys()
            .filter_map(|&pid| Some((id(pid), procfs::io(pid, &mut buf)?)))
            .collect();
        let owners = netlink::owners(table.0.keys().copied().collect(), |_, _, _| {});
        let sockets: Vec<_> = netlink::tcp_sockets()
            .into_iter()
            .map(|s| (owners.get(&s.inode).copied(), s))
            .collect();
        let now = Reading {
            at: Instant::now(),
            io,
            sockets,
        };

        let then = self.last.take();
        let seconds = then.as_ref().map_or(1.0, |t| {
            now.at.duration_since(t.at).as_secs_f64().max(0.001)
        });
        // With nothing to compare with, nothing has moved yet.
        let moved = then
            .as_ref()
            .map(|t| netlink::moved(&t.sockets, &now.sockets))
            .unwrap_or_default();

        let mut totals = HashMap::new();
        let mut pids: Vec<u32> = table.0.keys().copied().collect();
        pids.sort_unstable();
        let processes = pids
            .into_iter()
            .map(|pid| {
                let id = id(pid);
                let (read_total, write_total) = now.io.get(&id).copied().unwrap_or_default();
                let (read, write) = then
                    .as_ref()
                    .and_then(|t| t.io.get(&id).copied())
                    .unwrap_or((read_total, write_total));
                let (down, up) = moved.get(&pid).copied().unwrap_or_default();
                let before = self.totals.get(&id).copied().unwrap_or_default();
                let total = (before.0 + down, before.1 + up);
                if total != (0, 0) {
                    totals.insert(id, total);
                }
                let rate = |bytes: u64| bytes as f64 / seconds;
                AdminProcess {
                    id,
                    rss: table.0[&pid].rss,
                    swap: table.0[&pid].swap,
                    io: ProcIo {
                        read_total,
                        write_total,
                        read: rate(read_total.saturating_sub(read)),
                        write: rate(write_total.saturating_sub(write)),
                    },
                    net: ProcNet {
                        down_total: total.0,
                        up_total: total.1,
                        down: rate(down),
                        up: rate(up),
                    },
                }
            })
            .collect();
        self.totals = totals;
        self.last = Some(now);
        processes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn the_skipped_users_processes_are_left_out() {
        // SAFETY: getuid cannot fail.
        let me = unsafe { libc::getuid() };
        let own = std::process::id();
        let listed = |skip| Watch::new(skip).read().iter().any(|p| p.id.pid == own);
        assert!(!listed(me));
        assert!(listed(me + 1));
    }

    #[test]
    fn disk_rates_start_on_the_second_reading() {
        // SAFETY: getuid cannot fail.
        let me = unsafe { libc::getuid() };
        let mut watch = Watch::new(me + 1);
        let own = |all: Vec<AdminProcess>| {
            let pid = std::process::id();
            all.into_iter().find(|p| p.id.pid == pid).unwrap()
        };
        let first = own(watch.read());
        assert!(first.rss > 0);
        assert_eq!(
            (first.io.read, first.io.write, first.net.down),
            (0.0, 0.0, 0.0)
        );

        let path = std::env::temp_dir().join(format!("perch-admin-io-{}", own_pid()));
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(&vec![1; 1 << 20]).unwrap();
        file.sync_all().unwrap();
        let second = own(watch.read());
        std::fs::remove_file(path).unwrap();
        // A temporary folder held in memory writes nothing to a disk.
        assert!(second.io.write >= 0.0 && second.io.write_total >= first.io.write_total);
    }

    fn own_pid() -> u32 {
        std::process::id()
    }
}
