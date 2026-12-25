//! Reading processes from `/proc`. The parsers take text; `read` is the thin shell.

use std::collections::HashMap;
use std::io::Read;

/// The kernel cuts `comm` to this many bytes.
pub const COMM_MAX: usize = 15;

/// Fills `buf` with a small file such as those in `/proc`. Leaves it empty on failure.
pub fn read_into(path: &str, buf: &mut String) -> bool {
    buf.clear();
    let read = std::fs::File::open(path).and_then(|mut f| f.read_to_string(buf));
    if read.is_err() {
        buf.clear();
    }
    read.is_ok()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stat {
    pub comm: String,
    pub state: u8,
    pub ppid: u32,
    /// Controlling terminal as a device number, 0 for none.
    pub tty: u32,
    /// CPU time of the process itself, in clock ticks.
    pub ticks: u64,
    /// CPU time of the children it has waited for.
    pub child_ticks: u64,
    pub threads: u32,
    /// Start time in ticks since boot. With the PID it names a process for good.
    pub start: u64,
    /// Pages in RAM.
    pub pages: u64,
}

pub fn parse_stat(text: &str) -> Option<Stat> {
    // The name may hold spaces and brackets, so it ends at the last ')'.
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_owned();
    let f: Vec<&str> = text.get(close + 1..)?.split_ascii_whitespace().collect();
    // f[0] is field 3 of proc(5).
    let number = |field: usize| f.get(field - 3)?.parse::<i64>().ok();
    Some(Stat {
        comm,
        state: *f.first()?.as_bytes().first()?,
        ppid: number(4)? as u32,
        tty: number(7)? as u32,
        ticks: (number(14)? + number(15)?) as u64,
        child_ticks: (number(16)? + number(17)?) as u64,
        threads: number(20)? as u32,
        start: f.get(19)?.parse().ok()?,
        pages: number(24)?.max(0) as u64,
    })
}

#[derive(Debug, Default, PartialEq)]
pub struct Status {
    pub uid: u32,
    pub euid: u32,
    pub rss: u64,
    pub swap: u64,
    /// Voluntary context switches of the main thread.
    pub switches: u64,
}

pub fn parse_status(text: &str) -> Option<Status> {
    let mut status = Status::default();
    let mut has_uid = false;
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let mut values = rest
            .split_ascii_whitespace()
            .map(|v| v.parse::<u64>().unwrap_or(0));
        let first = values.next().unwrap_or(0);
        match key {
            "Uid" => {
                status.uid = first as u32;
                status.euid = values.next()? as u32;
                has_uid = true;
            }
            "VmRSS" => status.rss = first * 1024,
            "VmSwap" => status.swap = first * 1024,
            "voluntary_ctxt_switches" => status.switches = first,
            _ => {}
        }
    }
    has_uid.then_some(status)
}

/// `(RAM, swap)` in bytes from `/proc/<pid>/smaps_rollup`, with shared pages split.
pub fn parse_rollup(text: &str) -> Option<(u64, u64)> {
    let field = |key: &str| -> Option<u64> {
        let rest = text.lines().find_map(|l| l.strip_prefix(key))?;
        rest.trim().strip_suffix(" kB")?.trim().parse().ok()
    };
    Some((field("Pss:")? * 1024, field("SwapPss:")? * 1024))
}

pub fn real_memory(pid: u32, buf: &mut String) -> Option<(u64, u64)> {
    read_into(&format!("/proc/{pid}/smaps_rollup"), buf).then(|| parse_rollup(buf))?
}

/// `(bytes read, bytes written)` from `/proc/<pid>/io`.
pub fn parse_io(text: &str) -> Option<(u64, u64)> {
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.trim().parse().ok())
    };
    Some((field("read_bytes:")?, field("write_bytes:")?))
}

pub fn parse_cmdline(bytes: &[u8]) -> Vec<String> {
    let args = bytes.split(|&b| b == 0).filter(|a| !a.is_empty());
    args.map(|a| String::from_utf8_lossy(a).into_owned())
        .collect()
}

/// The path in the unified (v2) hierarchy.
pub fn parse_cgroup(text: &str) -> &str {
    text.lines()
        .find_map(|l| l.strip_prefix("0::"))
        .unwrap_or("")
}

#[derive(Debug, Clone, Default)]
pub struct Proc {
    pub pid: u32,
    pub stat: Stat,
    pub uid: u32,
    pub euid: u32,
    pub rss: u64,
    pub swap: u64,
    pub switches: u64,
    pub cmdline: Vec<String>,
    /// `None` when the kernel does not let us look.
    pub exe: Option<String>,
    pub cgroup: String,
}

fn link(path: String) -> Option<String> {
    let target = std::fs::read_link(path)
        .ok()?
        .to_string_lossy()
        .into_owned();
    // A binary replaced by a package upgrade shows as "/usr/bin/x (deleted)".
    Some(
        target
            .strip_suffix(" (deleted)")
            .map(str::to_owned)
            .unwrap_or(target),
    )
}

pub fn cwd(pid: u32) -> Option<String> {
    link(format!("/proc/{pid}/cwd"))
}

pub fn io(pid: u32, buf: &mut String) -> Option<(u64, u64)> {
    read_into(&format!("/proc/{pid}/io"), buf).then(|| parse_io(buf))?
}

pub fn stat(pid: u32, buf: &mut String) -> Option<Stat> {
    read_into(&format!("/proc/{pid}/stat"), buf).then(|| parse_stat(buf))?
}

/// Just the numbers a rate is worked out from, for a fraction of the cost of `read`.
pub fn counters(pid: u32, buf: &mut String) -> Option<Proc> {
    let stat = stat(pid, buf)?;
    numbers(pid, stat, buf)
}

/// What `status` adds to `stat`.
pub fn numbers(pid: u32, stat: Stat, buf: &mut String) -> Option<Proc> {
    read_into(&format!("/proc/{pid}/status"), buf).then_some(())?;
    let status = parse_status(buf)?;
    Some(Proc {
        pid,
        stat,
        uid: status.uid,
        euid: status.euid,
        rss: status.rss,
        swap: status.swap,
        switches: status.switches,
        ..Proc::default()
    })
}

/// Adds what a process was started as, which seldom changes.
pub fn describe(mut p: Proc, buf: &mut String) -> Proc {
    let pid = p.pid;
    p.cmdline = parse_cmdline(&std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default());
    p.exe = link(format!("/proc/{pid}/exe"));
    read_into(&format!("/proc/{pid}/cgroup"), buf);
    p.cgroup = parse_cgroup(buf).to_owned();
    p
}

pub fn read(pid: u32, buf: &mut String) -> Option<Proc> {
    let numbers = counters(pid, buf)?;
    Some(describe(numbers, buf))
}

pub fn pids() -> impl Iterator<Item = u32> {
    let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    entries.filter_map(|e| e.file_name().to_str()?.parse().ok())
}

#[derive(Debug, Clone, Default)]
pub struct Table(pub HashMap<u32, Proc>);

impl Table {
    pub fn read() -> Table {
        Table::of(read)
    }

    pub fn of(reader: fn(u32, &mut String) -> Option<Proc>) -> Table {
        let mut buf = String::new();
        let procs = pids().filter_map(|pid| reader(pid, &mut buf));
        Table(procs.map(|p| (p.pid, p)).collect())
    }

    pub fn get(&self, pid: u32) -> Option<&Proc> {
        self.0.get(&pid)
    }

    pub fn parent(&self, p: &Proc) -> Option<&Proc> {
        self.get(p.stat.ppid)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A process of user 1000 for table-driven tests.
    pub fn proc(pid: u32, ppid: u32, comm: &str, args: &[&str]) -> Proc {
        Proc {
            pid,
            stat: Stat {
                comm: comm.into(),
                state: b'S',
                ppid,
                start: u64::from(pid) * 10,
                ..Stat::default()
            },
            uid: 1000,
            euid: 1000,
            rss: 1 << 20,
            cmdline: args.iter().map(|a| a.to_string()).collect(),
            ..Proc::default()
        }
    }

    pub fn table(procs: impl IntoIterator<Item = Proc>) -> Table {
        Table(procs.into_iter().map(|p| (p.pid, p)).collect())
    }

    #[test]
    fn stat_with_spaces_and_brackets_in_the_name() {
        let line = "598950 (tmux: (server)) S 4315 598950 598950 34816 -1 4194560 1 2 3 4 110 40 7 3 20 0 6 0 8862200 1 2\n";
        let want = Stat {
            comm: "tmux: (server)".into(),
            state: b'S',
            ppid: 4315,
            tty: 34816,
            ticks: 150,
            child_ticks: 10,
            threads: 6,
            start: 8862200,
            pages: 2,
        };
        assert_eq!(parse_stat(line), Some(want));
        assert_eq!(parse_stat("1 (x) S 0"), None);
    }

    #[test]
    fn status_io_cmdline_cgroup() {
        let status = "Name:\tx\nUid:\t1000\t0\t0\t0\nVmRSS:\t  10 kB\nVmSwap:\t2 kB\nvoluntary_ctxt_switches:\t41\nnonvoluntary_ctxt_switches:\t9\n";
        assert_eq!(
            parse_status(status),
            Some(Status {
                uid: 1000,
                euid: 0,
                rss: 10240,
                swap: 2048,
                switches: 41
            })
        );
        assert_eq!(parse_status("Name:\tx\n"), None);
        let rollup = "55-7f ---p 0 00:00 0 [rollup]\nRss: 40 kB\nPss:   10 kB\nPss_Anon: 7 kB\nSwap: 8 kB\nSwapPss:  4 kB\n";
        assert_eq!(parse_rollup(rollup), Some((10240, 4096)));
        assert_eq!(
            parse_io("rchar: 9\nread_bytes: 4096\nwrite_bytes: 8192\ncancelled_write_bytes: 1\n"),
            Some((4096, 8192))
        );
        assert_eq!(parse_cmdline(b"node\0server.js\0"), ["node", "server.js"]);
        assert_eq!(
            parse_cgroup("1:x:/a\n0::/user.slice/a.scope\n"),
            "/user.slice/a.scope"
        );
    }
}
