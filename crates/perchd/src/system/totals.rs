//! The always-on numbers: CPU, memory, disks and network. Cheap enough for every refresh.

use super::netlink;
use super::procfs::read_into;
use perch_proto::{CpuTotals, Totals};
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::path::Path;
use std::time::{Duration, Instant};

const INVENTORY_TTL: Duration = Duration::from_secs(30);
pub(super) const SECTOR: u64 = 512;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct CpuTimes {
    user: u64,
    system: u64,
    idle: u64,
    total: u64,
}

/// The numbers of one `cpu` or `cpuN` line of `/proc/stat`.
fn parse_cpu_line(line: &str) -> CpuTimes {
    let mut t = [0u64; 8];
    for (slot, field) in t.iter_mut().zip(line.split_ascii_whitespace().skip(1)) {
        *slot = field.parse().unwrap_or(0);
    }
    let [user, nice, system, idle, iowait, irq, softirq, steal] = t;
    CpuTimes {
        user: user + nice,
        system: system + irq + softirq,
        idle: idle + iowait,
        total: user + nice + system + idle + iowait + irq + softirq + steal,
    }
}

/// The `cpu` line of `/proc/stat`, and how many `cpuN` lines follow it.
fn parse_cpu(stat: &str) -> (CpuTimes, u32) {
    let total = parse_cpu_line(stat.lines().next().unwrap_or(""));
    (total, parse_cpus(stat).len() as u32)
}

/// One entry per online logical CPU, in the kernel's order.
pub(super) fn parse_cpus(stat: &str) -> Vec<CpuTimes> {
    let each = stat.lines().skip(1).take_while(|l| l.starts_with("cpu"));
    each.map(parse_cpu_line).collect()
}

/// `(busy, user, system)` percentages.
pub(super) fn cpu_percent(now: CpuTimes, then: CpuTimes) -> (f64, f64, f64) {
    let total = now.total.saturating_sub(then.total);
    if total == 0 {
        return (0.0, 0.0, 0.0);
    }
    let part =
        |a: u64, b: u64| (a.saturating_sub(b) as f64 * 100.0 / total as f64).clamp(0.0, 100.0);
    let idle = part(now.idle, then.idle);
    (
        100.0 - idle,
        part(now.user, then.user),
        part(now.system, then.system),
    )
}

#[derive(Debug, Default, PartialEq)]
struct Memory {
    total: u64,
    available: u64,
    cached: u64,
    swap_total: u64,
    swap_free: u64,
}

fn parse_meminfo(text: &str) -> Memory {
    let mut m = Memory::default();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let bytes = rest
            .split_ascii_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            * 1024;
        match key {
            "MemTotal" => m.total = bytes,
            "MemAvailable" => m.available = bytes,
            "Cached" | "SReclaimable" => m.cached += bytes,
            "SwapTotal" => m.swap_total = bytes,
            "SwapFree" => m.swap_free = bytes,
            _ => {}
        }
    }
    m
}

fn parse_pressure(text: &str) -> Option<f64> {
    let some = text.lines().find(|l| l.starts_with("some "))?;
    some.split_ascii_whitespace()
        .find_map(|f| f.strip_prefix("avg10="))?
        .parse()
        .ok()
}

fn parse_loadavg(text: &str) -> [f64; 3] {
    let mut fields = text.split_ascii_whitespace();
    std::array::from_fn(|_| fields.next().and_then(|v| v.parse().ok()).unwrap_or(0.0))
}

/// One line of `/proc/diskstats`.
#[derive(Debug, Default, PartialEq)]
pub(super) struct DiskStat<'a> {
    pub name: &'a str,
    pub sectors_read: u64,
    pub sectors_written: u64,
    /// Time spent with a request in flight.
    pub busy_ms: u64,
}

pub(super) fn parse_diskstats(text: &str) -> impl Iterator<Item = DiskStat<'_>> {
    text.lines().filter_map(|line| {
        let mut f = line.split_ascii_whitespace().skip(2);
        let name = f.next()?;
        let sectors_read = f.nth(2)?.parse().ok()?;
        let sectors_written = f.nth(3)?.parse().ok()?;
        let busy_ms = f.nth(2).and_then(|v| v.parse().ok()).unwrap_or(0);
        Some(DiskStat {
            name,
            sectors_read,
            sectors_written,
            busy_ms,
        })
    })
}

/// `(interface, bytes received, bytes sent)` per line of `/proc/net/dev`.
pub(super) fn parse_net_dev(text: &str) -> impl Iterator<Item = (&str, u64, u64)> {
    text.lines().filter_map(|line| {
        let (name, rest) = line.split_once(':')?;
        let mut f = rest.split_ascii_whitespace();
        let received = f.next()?.parse().ok()?;
        let sent = f.nth(7)?.parse().ok()?;
        Some((name.trim(), received, sent))
    })
}

/// Spaces and tabs in `/proc/self/mounts` are written as `\040`.
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let octal = bytes.get(i + 1..i + 4).filter(|_| bytes[i] == b'\\');
        match octal.and_then(|o| u8::from_str_radix(std::str::from_utf8(o).ok()?, 8).ok()) {
            Some(byte) => {
                out.push(byte);
                i += 4;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `(mount point, type)` of real filesystems, one per device. Btrfs subvolumes and bind mounts
/// share a source. Anything not on a block device (tmpfs, overlay, network, FUSE) is
/// left out, which also keeps `statvfs` from hanging on a dead server.
pub(super) fn real_mounts(mounts: &str) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut points = Vec::new();
    for line in mounts.lines() {
        let mut f = line.split(' ');
        let (Some(source), Some(point), Some(kind)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        let device = match kind {
            "zfs" => source.split('/').next().unwrap_or(source),
            "squashfs" | "iso9660" | "udf" => continue,
            _ if source.starts_with("/dev/") && !source.starts_with("/dev/loop") => source,
            _ => continue,
        };
        if seen.insert(device) {
            points.push((unescape(point), kind.to_owned()));
        }
    }
    points
}

/// `(total, used)` bytes, counted the way `df` does.
pub(super) fn filesystem_size(point: &str) -> Option<(u64, u64)> {
    let path = CString::new(point).ok()?;
    // SAFETY: `path` is a C string and `stat` is a plain struct the call fills in.
    let stat = unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut stat) == 0).then_some(stat)?
    };
    let unit = stat.f_frsize as u64;
    Some((
        stat.f_blocks as u64 * unit,
        (stat.f_blocks - stat.f_bfree) as u64 * unit,
    ))
}

/// Bytes moved since the previous reading, summed over the devices seen both times.
/// A counter that went backwards (reset, replug) adds nothing.
fn moved(now: &HashMap<String, (u64, u64)>, then: &HashMap<String, (u64, u64)>) -> (u64, u64) {
    now.iter()
        .fold((0, 0), |sum, (name, &(a, b))| match then.get(name) {
            Some(&(x, y)) => (sum.0 + a.saturating_sub(x), sum.1 + b.saturating_sub(y)),
            None => sum,
        })
}

struct Reading {
    at: Instant,
    cpu: CpuTimes,
    disks: HashMap<String, (u64, u64)>,
    net: HashMap<String, (u64, u64)>,
}

struct Inventory {
    at: Instant,
    disks: HashSet<String>,
    nics: HashSet<String>,
}

/// Physical devices have a `device` link; partitions, loop, zram, dm and tunnels do not.
pub(super) fn physical(class: &Path) -> HashSet<String> {
    let entries = std::fs::read_dir(class).into_iter().flatten().flatten();
    entries
        .filter(|e| Path::new(&e.path()).join("device").exists())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

impl Inventory {
    fn read() -> Inventory {
        let mut nics = physical(Path::new("/sys/class/net"));
        if nics.is_empty() {
            nics.extend(netlink::default_route().map(|r| r.interface));
        }
        Inventory {
            at: Instant::now(),
            disks: physical(Path::new("/sys/block")),
            nics,
        }
    }
}

pub struct Sampler {
    /// Percent busy per logical CPU between the last two samples.
    pub threads: Vec<f64>,
    threads_then: Vec<CpuTimes>,
    last: Option<Reading>,
    inventory: Inventory,
    buf: String,
}

impl Sampler {
    pub fn new() -> Sampler {
        Sampler {
            threads: Vec::new(),
            threads_then: Vec::new(),
            last: None,
            inventory: Inventory::read(),
            buf: String::new(),
        }
    }

    fn file(&mut self, path: &str) -> &str {
        read_into(path, &mut self.buf);
        &self.buf
    }

    /// Everything except `health`. Rates are zero on the first call.
    pub fn sample(&mut self) -> Totals {
        if self.inventory.at.elapsed() >= INVENTORY_TTL {
            self.inventory = Inventory::read();
        }
        let at = Instant::now();
        let stat = self.file("/proc/stat");
        let (cpu, cores) = parse_cpu(stat);
        let threads = parse_cpus(stat);
        self.threads = if threads.len() == self.threads_then.len() {
            threads
                .iter()
                .zip(&self.threads_then)
                .map(|(&now, &then)| cpu_percent(now, then).0)
                .collect()
        } else {
            vec![0.0; threads.len()]
        };
        self.threads_then = threads;
        let memory = parse_meminfo(self.file("/proc/meminfo"));
        let mem_pressure = parse_pressure(self.file("/proc/pressure/memory"));
        let load = parse_loadavg(self.file("/proc/loadavg"));

        read_into("/proc/diskstats", &mut self.buf);
        let disks: HashMap<String, (u64, u64)> = parse_diskstats(&self.buf)
            .filter(|d| self.inventory.disks.contains(d.name))
            .map(|d| {
                let bytes = (d.sectors_read * SECTOR, d.sectors_written * SECTOR);
                (d.name.to_owned(), bytes)
            })
            .collect();
        read_into("/proc/net/dev", &mut self.buf);
        let net: HashMap<String, (u64, u64)> = parse_net_dev(&self.buf)
            .filter(|n| self.inventory.nics.contains(n.0))
            .map(|(name, rx, tx)| (name.to_owned(), (rx, tx)))
            .collect();

        let (disk_total, disk_used) = real_mounts(self.file("/proc/self/mounts"))
            .iter()
            .filter_map(|(point, _)| filesystem_size(point))
            .fold((0, 0), |sum, (total, used)| (sum.0 + total, sum.1 + used));

        let sum = |m: &HashMap<String, (u64, u64)>| {
            m.values().fold((0, 0), |s, v| (s.0 + v.0, s.1 + v.1))
        };
        let (disk_read_total, disk_write_total) = sum(&disks);
        let (net_down_total, net_up_total) = sum(&net);

        let now = Reading {
            at,
            cpu,
            disks,
            net,
        };
        let mut totals = Totals {
            cpu: CpuTotals {
                cores,
                load,
                ..CpuTotals::default()
            },
            mem_total: memory.total,
            mem_used: memory.total.saturating_sub(memory.available),
            mem_cached: memory.cached,
            mem_pressure,
            swap_total: memory.swap_total,
            swap_used: memory.swap_total.saturating_sub(memory.swap_free),
            disk_total,
            disk_used,
            disk_read_total,
            disk_write_total,
            net_down_total,
            net_up_total,
            ..Totals::default()
        };
        if let Some(then) = &self.last {
            let seconds = now.at.duration_since(then.at).as_secs_f64().max(0.001);
            (totals.cpu.used, totals.cpu.user, totals.cpu.system) = cpu_percent(now.cpu, then.cpu);
            let (read, written) = moved(&now.disks, &then.disks);
            let (down, up) = moved(&now.net, &then.net);
            totals.disk_read = read as f64 / seconds;
            totals.disk_write = written as f64 / seconds;
            totals.net_down = down as f64 / seconds;
            totals.net_up = up as f64 / seconds;
        }
        self.last = Some(now);
        totals
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_counts_iowait_as_idle_and_guest_once() {
        let (then, cores) =
            parse_cpu("cpu  100 0 50 800 50 0 0 0 10 0\ncpu0 1 1\ncpu1 1 1\nintr 5\n");
        let (now, _) = parse_cpu("cpu  160 0 70 900 70 0 0 0 20 0\n");
        assert_eq!(cores, 2);
        assert_eq!(cpu_percent(now, then), (40.0, 30.0, 10.0));
        assert_eq!(cpu_percent(then, now), (0.0, 0.0, 0.0));
        let each = parse_cpus("cpu  9 9 9 9\ncpu0 10 0 0 90\ncpu1 0 0 30 70\nintr 5\n");
        let zero = CpuTimes::default();
        let busy: Vec<f64> = each.iter().map(|&c| cpu_percent(c, zero).0).collect();
        assert_eq!(busy, [10.0, 30.0]);
    }

    #[test]
    fn meminfo_is_in_bytes() {
        let m = parse_meminfo("MemTotal: 1000 kB\nMemAvailable: 400 kB\nCached: 100 kB\nSwapCached: 9 kB\nSReclaimable: 20 kB\nSwapTotal: 50 kB\nSwapFree: 30 kB\n");
        let kb = |n: u64| n * 1024;
        assert_eq!(
            m,
            Memory {
                total: kb(1000),
                available: kb(400),
                cached: kb(120),
                swap_total: kb(50),
                swap_free: kb(30)
            }
        );
    }

    #[test]
    fn pressure_and_load() {
        assert_eq!(
            parse_pressure("some avg10=1.50 avg60=0.14 total=5\nfull avg10=9.00\n"),
            Some(1.5)
        );
        assert_eq!(parse_pressure(""), None);
        assert_eq!(
            parse_loadavg("3.12 2.45 1.91 5/3383 2822571\n"),
            [3.12, 2.45, 1.91]
        );
    }

    #[test]
    fn diskstats_and_net_dev_columns() {
        let disks: Vec<_> =
            parse_diskstats(" 259 0 nvme0n1 10 1 222 3 20 2 444 4 0 5 6\n").collect();
        assert_eq!(
            disks,
            [DiskStat {
                name: "nvme0n1",
                sectors_read: 222,
                sectors_written: 444,
                busy_ms: 5
            }]
        );
        let net =
            "Inter-|   Receive\n face |bytes\n  wlp1s0: 1000 5 0 0 0 0 0 0 2000 6 0 0 0 0 0 0\n";
        assert_eq!(
            parse_net_dev(net).collect::<Vec<_>>(),
            [("wlp1s0", 1000, 2000)]
        );
    }

    #[test]
    fn one_mount_per_real_device() {
        let mounts = "/dev/nvme0n1p3 / btrfs rw,subvol=/root 0 0\n\
            /dev/nvme0n1p3 /home btrfs rw,subvol=/home 0 0\n\
            /dev/nvme0n1p2 /boot ext4 rw 0 0\n\
            /dev/loop1 /snap/core/1 squashfs ro 0 0\n\
            tmpfs /tmp tmpfs rw 0 0\n\
            overlay /var/lib/o overlay rw 0 0\n\
            server:/x /mnt/nfs nfs rw 0 0\n\
            portal /run/user/1/doc fuse.portal rw 0 0\n\
            /dev/sda1 /media/My\\040Disk vfat rw 0 0\n\
            tank/home /tank zfs rw 0 0\n\
            tank/data /tank/data zfs rw 0 0\n";
        let real: Vec<(String, String)> = real_mounts(mounts);
        let points: Vec<&str> = real.iter().map(|m| m.0.as_str()).collect();
        assert_eq!(points, ["/", "/boot", "/media/My Disk", "/tank"]);
        assert_eq!(real[0].1, "btrfs");
    }

    #[test]
    fn counter_resets_and_new_devices_add_nothing() {
        let map =
            |v: &[(&str, u64, u64)]| v.iter().map(|&(n, a, b)| (n.to_owned(), (a, b))).collect();
        let then: HashMap<_, _> = map(&[("a", 100, 100), ("gone", 500, 500)]);
        let now = map(&[("a", 40, 150), ("new", 900, 900)]);
        assert_eq!(moved(&now, &then), (0, 50));
    }
}
