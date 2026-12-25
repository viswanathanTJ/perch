//! What the Details pages and the dashboard show. Everything is read without privileges,
//! only while the window asks, and dropped soon after.

pub(super) mod gpu;
mod identity;
mod links;
mod power;
mod storage;

use super::procfs::read_into;
use super::scan;
use super::totals::{self, CpuTimes};
use perch_proto::*;
use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A reading older than this says nothing about current rates.
const STALE: Duration = Duration::from_secs(10);
/// Callers this close together share one answer.
const FRESH: Duration = Duration::from_secs(1);
const BASELINE: Duration = Duration::from_millis(100);
/// Everything is dropped after this long without a caller.
const UNUSED: Duration = Duration::from_secs(30);
/// How often the refresh reads temperatures, graphics and battery while nobody is looking.
const UNWATCHED_EVERY: Duration = Duration::from_secs(10);
/// Asking the battery goes through the firmware, which costs milliseconds of CPU.
const BATTERY_EVERY: Duration = Duration::from_secs(10);
/// How often a slow sensor chip is asked: by the refresh while someone looks, and
/// while nobody does. Such a chip can take 20 ms to answer, and the processor's
/// temperature, which the top bar shows, is never one of them.
const SLOW_CHIP_EVERY: Duration = Duration::from_secs(60);
/// The same for `GetHardware`, whose temperatures are on screen as figures.
const SLOW_CHIP_EVERY_ASKED: Duration = Duration::from_secs(20);
const SLOW_CHIP_UNWATCHED: Duration = Duration::from_secs(300);

/// A small file's content without the surrounding space, unless it is empty.
fn text(path: impl AsRef<Path>) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn number<T: FromStr>(path: impl AsRef<Path>) -> Option<T> {
    text(path)?.parse().ok()
}

/// The entries of a folder, by name, with `cpu2` before `cpu10`.
fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort_by_key(|n| {
        let digits = n.trim_start_matches(|c: char| !c.is_ascii_digit());
        let number: u64 = digits.parse().unwrap_or(0);
        (n[..n.len() - digits.len()].to_owned(), number, n.clone())
    });
    names
}

/// The entries called `prefix` and a number, such as `cpu0` but not `cpufreq`.
fn numbered(dir: &Path, prefix: &str) -> Vec<String> {
    let numbered = |n: &String| {
        n.strip_prefix(prefix)
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    };
    names(dir).into_iter().filter(numbered).collect()
}

/// The counters that rates are worked out from.
struct Counters {
    at: Instant,
    cpus: Vec<CpuTimes>,
    disks: HashMap<String, storage::Count>,
    links: HashMap<String, (u64, u64)>,
    gpu: gpu::Usage,
}

impl Counters {
    fn read(cards: &[gpu::Card], holders: &Mutex<gpu::Holders>) -> Counters {
        let mut buf = String::new();
        read_into("/proc/stat", &mut buf);
        let cpus = totals::parse_cpus(&buf);
        read_into("/proc/diskstats", &mut buf);
        let disks = storage::counts(&buf);
        read_into("/proc/net/dev", &mut buf);
        let links = totals::parse_net_dev(&buf)
            .map(|(name, received, sent)| (name.to_owned(), (received, sent)))
            .collect();
        let gpu = if cards.is_empty() {
            gpu::Usage::default()
        } else {
            let mut holders = holders.lock().unwrap();
            // SAFETY: getuid cannot fail.
            holders.usage(Path::new("/proc"), unsafe { libc::getuid() })
        };
        Counters {
            at: Instant::now(),
            cpus,
            disks,
            links,
            gpu,
        }
    }
}

/// What does not change while the machine is up, read once.
struct Fixed {
    system: SystemInfo,
    cpu: CpuInfo,
    memory: MemoryInfo,
    cards: Vec<gpu::Card>,
}

impl Fixed {
    fn read() -> Fixed {
        let sys = Path::new("/sys");
        let udev = Path::new("/run/udev/data");
        let pci_ids = ["/usr/share/misc/pci.ids", "/usr/share/hwdata/pci.ids"].map(Path::new);
        Fixed {
            system: identity::system(Path::new("/")),
            cpu: identity::cpu(Path::new("/proc"), sys),
            memory: identity::memory(&text(udev.join("+dmi:id")).unwrap_or_default()),
            cards: gpu::cards(&sys.join("class/drm"), udev, &pci_ids),
        }
    }
}

#[derive(Default)]
pub struct Sampler {
    fixed: Option<Fixed>,
    firmware: Firmware,
    last: Option<(Counters, Hardware)>,
    wifi: links::WifiSpeeds,
    asked: Option<Instant>,
}

/// What is live, but slow enough to ask the firmware for that it is kept for a while.
#[derive(Default)]
struct Firmware {
    sensors: power::Sensors,
    battery: Option<(Instant, Vec<Battery>)>,
}

impl Firmware {
    fn batteries(&mut self, sys: &Path, kept_for: Duration) -> &[Battery] {
        let old = self.battery.as_ref();
        if old.is_none_or(|(at, _)| at.elapsed() >= kept_for) {
            let batteries = power::batteries(&sys.join("class/power_supply"));
            self.battery = Some((Instant::now(), batteries));
        }
        self.battery.as_ref().map_or(&[], |b| &b.1)
    }
}

impl Sampler {
    pub fn read(&mut self, holders: &Mutex<gpu::Holders>) -> Hardware {
        self.asked = Some(Instant::now());
        if let Some((counters, hardware)) = &self.last {
            if counters.at.elapsed() < FRESH {
                return hardware.clone();
            }
        }
        let fixed = self.fixed.get_or_insert_with(Fixed::read);
        let then = match self.last.take() {
            Some((counters, _)) if counters.at.elapsed() < STALE => counters,
            _ => {
                let baseline = Counters::read(&fixed.cards, holders);
                std::thread::sleep(BASELINE);
                baseline
            }
        };
        let now = Counters::read(&fixed.cards, holders);
        let hardware = assemble(fixed, &then, &now, &mut self.firmware, &mut self.wifi);
        self.last = Some((now, hardware.clone()));
        hardware
    }

    /// Frees the readings once nobody has asked for a while. What was found out about
    /// the machine stays.
    pub fn expire(&mut self) -> bool {
        if self.asked.is_some_and(|at| at.elapsed() < UNUSED) {
            return false;
        }
        self.wifi = Default::default();
        self.last.take().is_some()
    }
}

fn assemble(
    fixed: &Fixed,
    then: &Counters,
    now: &Counters,
    firmware: &mut Firmware,
    wifi: &mut links::WifiSpeeds,
) -> Hardware {
    let sys = Path::new("/sys");
    let elapsed = now.at.duration_since(then.at).max(Duration::from_millis(1));
    let seconds = elapsed.as_secs_f64();
    let class = sys.join("class/hwmon");
    let sensors = firmware.sensors.read(&class, None, SLOW_CHIP_EVERY_ASKED);
    let sensors = power::with_processor(sensors, &sys.join("class/thermal"));

    let mut cpu = fixed.cpu.clone();
    cpu.threads = now.cpus.len() as u32;
    cpu.per_thread = per_thread(&then.cpus, &now.cpus);
    cpu.mhz = identity::current_mhz(&sys.join("devices/system/cpu"));
    cpu.temp_c = sensors
        .iter()
        .find(|s| s.kind == SensorKind::Temperature && s.label == power::PROCESSOR)
        .map(|s| s.value);

    let mut system = fixed.system.clone();
    system.uptime = scan::uptime() as u64;

    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    Hardware {
        system,
        cpu,
        memory: fixed.memory.clone(),
        gpus: fixed
            .cards
            .iter()
            .map(|c| c.read(&then.gpu, &now.gpu, elapsed))
            .collect(),
        drives: storage::drives(&sys.join("block"), &then.disks, &now.disks, seconds),
        filesystems: storage::filesystems(&mounts),
        links: links::links(
            &sys.join("class/net"),
            &then.links,
            &now.links,
            seconds,
            links::addresses(),
            |name| wifi.of(name),
        ),
        batteries: firmware.batteries(sys, BATTERY_EVERY).to_vec(),
        sensors,
    }
}

/// What the refresh reads of the hardware, as cheaply as can be.
pub struct Live {
    cards: Vec<gpu::Card>,
    usage: Option<(Instant, gpu::Usage)>,
    firmware: Firmware,
    last: Option<(Instant, Now)>,
}

#[derive(Debug, Clone, Default)]
pub struct Now {
    /// The processor.
    pub temp_c: Option<f64>,
    pub temperatures: Vec<(String, f64)>,
    pub battery: Option<BatteryLevel>,
    pub battery_watts: Option<f64>,
    pub gpu_pct: Option<f64>,
}

impl Default for Live {
    fn default() -> Self {
        let drm = Path::new("/sys/class/drm");
        Live {
            // Without the id list, as the names are not needed here.
            cards: gpu::cards(drm, Path::new("/run/udev/data"), &[]),
            usage: None,
            firmware: Default::default(),
            last: None,
        }
    }
}

impl Live {
    /// `watched` says that someone has lately asked for details, and wants them fresh.
    pub fn read(&mut self, holders: &Mutex<gpu::Holders>, watched: bool) -> Now {
        match &self.last {
            Some((at, now)) if !watched && at.elapsed() < UNWATCHED_EVERY => now.clone(),
            _ => {
                let now = self.read_afresh(holders, watched);
                self.last = Some((Instant::now(), now.clone()));
                now
            }
        }
    }

    /// Graphics use is added up from the open devices the last scan of processes saw.
    fn read_afresh(&mut self, holders: &Mutex<gpu::Holders>, watched: bool) -> Now {
        let sys = Path::new("/sys");
        let chips_every = match watched {
            true => SLOW_CHIP_EVERY,
            false => SLOW_CHIP_UNWATCHED,
        };
        let sensors = self.firmware.sensors.read(
            &sys.join("class/hwmon"),
            Some(SensorKind::Temperature),
            chips_every,
        );
        let sensors = power::with_processor(sensors, &sys.join("class/thermal"));
        let temperatures: Vec<(String, f64)> =
            sensors.into_iter().map(|s| (s.label, s.value)).collect();
        let processor = temperatures.iter().find(|t| t.0 == power::PROCESSOR);
        let temp_c = processor.map(|t| t.1);

        let batteries = self.firmware.batteries(sys, BATTERY_EVERY).iter();
        // One figure for the top bar and the graph.
        let battery_watts = batteries
            .clone()
            .filter_map(|b| b.watts)
            .reduce(|a, b| a + b);
        let battery = batteries.clone().next().map(|b| BatteryLevel {
            charge_pct: b.charge_pct,
            charging: b.state == BatteryState::Charging,
            watts: battery_watts,
        });

        let now = (Instant::now(), holders.lock().unwrap().known());
        let gpu_pct = self.usage.as_ref().and_then(|then| {
            let elapsed = now.0.duration_since(then.0);
            let busy = |c: &gpu::Card| c.busy(&then.1, &now.1, elapsed);
            self.cards.iter().filter_map(busy).reduce(f64::max)
        });
        self.usage = Some(now);

        Now {
            temp_c,
            temperatures,
            battery,
            battery_watts,
            gpu_pct,
        }
    }
}

/// Percent busy per logical CPU; all zero if a CPU came or went in between.
fn per_thread(then: &[CpuTimes], now: &[CpuTimes]) -> Vec<f64> {
    if then.len() != now.len() {
        return vec![0.0; now.len()];
    }
    then.iter()
        .zip(now)
        .map(|(&then, &now)| totals::cpu_percent(now, then).0)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// A made-up tree of small files, removed when dropped.
    pub struct Tree(pub PathBuf);

    impl Tree {
        pub fn new(name: &str, files: &[(&str, &str)]) -> Tree {
            let root =
                std::env::temp_dir().join(format!("perchd-hw-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let tree = Tree(root);
            for (path, content) in files {
                tree.file(path, content);
            }
            tree
        }

        pub fn file(&self, path: &str, content: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }

        pub fn link(&self, path: &str, target: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(target, path).unwrap();
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn folder_entries_sort_by_their_number() {
        let tree = Tree::new(
            "names",
            &[("cpu10/x", ""), ("cpu2/x", ""), ("cpufreq/x", "")],
        );
        assert_eq!(super::numbered(tree.path(), "cpu"), ["cpu2", "cpu10"]);
    }

    /// Reads this machine, whatever it is: nothing may panic, and rates must be sane.
    #[test]
    fn this_machine_can_be_read() {
        let mut sampler = super::Sampler::default();
        let holders = Default::default();
        let first = sampler.read(&holders);
        assert!(first.cpu.threads > 0);
        assert_eq!(first.cpu.per_thread.len(), first.cpu.threads as usize);
        assert!(first
            .cpu
            .per_thread
            .iter()
            .all(|p| (0.0..=100.0).contains(p)));
        assert_eq!(sampler.read(&holders), first);
        assert!(!sampler.expire());
    }
}
