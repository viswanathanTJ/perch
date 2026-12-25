//! Graphics cards. Drivers that keep no total of how busy they are get one added up from
//! the `fdinfo` of the user's own processes.

use super::{number, numbered, text};
use perch_proto::{EngineKind, Gpu, GpuEngine};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::io::BufRead;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Finding who holds a card means looking at every open file, so it is done this seldom
/// here: the scans of the processes keep the list up to date in between.
const SEARCH_EVERY: Duration = Duration::from_secs(600);
/// Drivers of screens that are not graphics hardware.
const VIRTUAL: &[&str] = &["simple-framebuffer", "simpledrm", "evdi", "vkms"];

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Engine {
    ns: u64,
    cycles: u64,
    total_cycles: u64,
    capacity: u64,
}

/// One open of a graphics device, however many descriptors share it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Client {
    /// The process holding it; the oldest, when several share it.
    pid: u32,
    engines: BTreeMap<String, Engine>,
    resident: u64,
}

/// Clients by `(PCI slot, client id)`.
pub type Usage = HashMap<(String, u64), Client>;

fn parse_fdinfo(fdinfo: &str) -> Option<((String, u64), Client)> {
    let mut slot = "";
    let mut id = None;
    let mut client = Client::default();
    for line in fdinfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let mut words = value.split_ascii_whitespace();
        let first = words.next().unwrap_or("");
        let number = first.parse::<u64>().unwrap_or(0);
        let engine = |client: &mut Client, class: &str, set: fn(&mut Engine, u64)| {
            set(client.engines.entry(class.to_owned()).or_default(), number);
        };
        if key == "drm-client-id" {
            id = first.parse().ok();
        } else if key == "drm-pdev" {
            slot = first;
        } else if let Some(class) = key.strip_prefix("drm-engine-capacity-") {
            engine(&mut client, class, |e, n| e.capacity = n);
        } else if let Some(class) = key.strip_prefix("drm-engine-") {
            engine(&mut client, class, |e, n| e.ns = n);
        } else if let Some(class) = key.strip_prefix("drm-cycles-") {
            engine(&mut client, class, |e, n| e.cycles = n);
        } else if let Some(class) = key.strip_prefix("drm-total-cycles-") {
            engine(&mut client, class, |e, n| e.total_cycles = n);
        } else if key.starts_with("drm-resident-") {
            let unit = match words.next() {
                Some("KiB") => 1 << 10,
                Some("MiB") => 1 << 20,
                Some("GiB") => 1 << 30,
                _ => 1,
            };
            client.resident += number * unit;
        }
    }
    Some(((slot.to_owned(), id?), client))
}

/// An open graphics device: the process that holds it, and the `fdinfo` of it.
pub type Files = Vec<(u32, PathBuf)>;

/// Whether an open file with this target is a graphics device.
pub fn is_card(target: &str) -> bool {
    target.starts_with("/dev/dri/")
}

/// The `fdinfo` of descriptor `fd` of the process whose folder is `dir`.
pub fn fdinfo(dir: &Path, fd: &str) -> PathBuf {
    dir.join("fdinfo").join(fd)
}

/// Reads each client once, and forgets the other files of it until the next search.
fn read_usage(files: &mut Files) -> Usage {
    let mut usage = Usage::new();
    files.retain(|(pid, file)| {
        // A file since closed, or reused for something else, parses as nothing.
        let Some((key, mut client)) = text(file).and_then(|t| parse_fdinfo(&t)) else {
            return false;
        };
        client.pid = *pid;
        match usage.entry(key) {
            Entry::Vacant(free) => {
                free.insert(client);
                true
            }
            Entry::Occupied(_) => false,
        }
    });
    usage
}

/// The open graphics devices among the processes of `uid`.
fn search(proc: &Path, uid: u32) -> Files {
    let mut found = Vec::new();
    for pid in numbered(proc, "") {
        let dir = proc.join(&pid);
        if std::fs::metadata(&dir).map_or(true, |m| m.uid() != uid) {
            continue;
        }
        for fd in std::fs::read_dir(dir.join("fd"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let holds_a_card =
                std::fs::read_link(fd.path()).is_ok_and(|t| is_card(&t.to_string_lossy()));
            if let Some(name) = fd.file_name().to_str().filter(|_| holds_a_card) {
                found.push((pid.parse().unwrap_or(0), fdinfo(&dir, name)));
            }
        }
    }
    found
}

/// The open graphics devices found last time.
#[derive(Default)]
pub struct Holders {
    files: Files,
    searched: Option<Instant>,
}

impl Holders {
    /// What the processes of `uid` have done on the graphics cards. A program that has
    /// just opened one is noticed at the next search.
    pub fn usage(&mut self, proc: &Path, uid: u32) -> Usage {
        if self.searched.is_none_or(|at| at.elapsed() >= SEARCH_EVERY) {
            self.found(search(proc, uid));
        }
        self.known()
    }

    /// What someone who has just looked through the open files saw.
    pub fn found(&mut self, files: Files) {
        self.files = files;
        self.searched = Some(Instant::now());
    }

    /// Adds what a look through only some of the processes saw.
    pub fn add(&mut self, files: Files) {
        let new: Vec<_> = files
            .into_iter()
            .filter(|f| !self.files.contains(f))
            .collect();
        self.files.extend(new);
    }

    /// The same, of the devices already known: no search.
    pub fn known(&mut self) -> Usage {
        read_usage(&mut self.files)
    }
}

/// Percent busy between two readings, per engine class of each group of clients that
/// `group` names.
fn shares<'a, G: std::hash::Hash + Eq>(
    then: &Usage,
    now: &'a Usage,
    elapsed: Duration,
    group: impl Fn(&'a (String, u64), &Client) -> Option<G>,
) -> HashMap<(G, &'a str), f64> {
    // Per class: the work done, and the cycles the clock went through.
    let mut classes: HashMap<(G, &str), (u64, u64, u64, u64)> = HashMap::new();
    for (key, client) in now {
        for (class, engine) in &client.engines {
            let Some(group) = group(key, client) else {
                break;
            };
            let sum = classes.entry((group, class)).or_default();
            sum.3 = sum.3.max(engine.capacity);
            // A client seen for the first time may have been working for a long while.
            let Some(old) = then.get(key).and_then(|c| c.engines.get(class)) else {
                continue;
            };
            sum.0 += engine.ns.saturating_sub(old.ns);
            sum.1 += engine.cycles.saturating_sub(old.cycles);
            sum.2 = sum
                .2
                .max(engine.total_cycles.saturating_sub(old.total_cycles));
        }
    }
    let percent = |(ns, cycles, total, capacity): (u64, u64, u64, u64)| {
        let capacity = capacity.max(1) as f64;
        let share = if total > 0 {
            cycles as f64 / total as f64
        } else {
            ns as f64 / elapsed.as_nanos().max(1) as f64
        };
        (share / capacity * 100.0).min(100.0)
    };
    classes
        .into_iter()
        .map(|(key, sum)| (key, percent(sum)))
        .collect()
}

/// The busiest engine class of a card between two readings, in percent.
fn busy(then: &Usage, now: &Usage, slot: &str, elapsed: Duration) -> Option<f64> {
    let classes = shares(then, now, elapsed, |key, _| (key.0 == slot).then_some(()));
    classes.into_values().reduce(f64::max)
}

fn engine_kind(class: &str) -> Option<EngineKind> {
    Some(match class {
        "render" | "gfx" | "rcs" => EngineKind::Render,
        "video" | "video-enhance" | "dec" | "enc" | "enc_1" | "jpeg" | "vcs" | "vecs" => {
            EngineKind::Video
        }
        "copy" | "sdma" | "bcs" => EngineKind::Copy,
        "compute" | "ccs" => EngineKind::Compute,
        _ => return None,
    })
}

/// Each kind of engine the card's clients name, with the busiest of that kind.
fn engines(then: &Usage, now: &Usage, slot: &str, elapsed: Duration) -> Vec<GpuEngine> {
    let classes = shares(then, now, elapsed, |key, _| (key.0 == slot).then_some(()));
    let kinds = [
        EngineKind::Render,
        EngineKind::Video,
        EngineKind::Copy,
        EngineKind::Compute,
    ];
    kinds
        .into_iter()
        .filter_map(|kind| {
            let of_kind = classes
                .iter()
                .filter(|(k, _)| engine_kind(k.1) == Some(kind));
            let busy_pct = of_kind.map(|(_, &p)| p).reduce(f64::max)?;
            Some(GpuEngine { kind, busy_pct })
        })
        .collect()
}

/// How busy each process kept its busiest engine, in percent.
pub fn per_process(then: &Usage, now: &Usage, elapsed: Duration) -> HashMap<u32, f64> {
    let classes = shares(then, now, elapsed, |key, client| {
        Some((client.pid, key.0.as_str()))
    });
    let mut processes: HashMap<u32, f64> = HashMap::new();
    for (((pid, _), _), percent) in classes {
        let busiest = processes.entry(pid).or_default();
        *busiest = busiest.max(percent);
    }
    processes
}

/// `(vendor, device)` names from a `pci.ids` file.
fn pci_names(ids: impl BufRead, vendor: &str, device: &str) -> (Option<String>, Option<String>) {
    let mut found = None;
    for line in ids.lines().map_while(Result::ok) {
        if found.is_none() {
            found = line
                .strip_prefix(vendor)
                .and_then(|l| l.strip_prefix("  "))
                .map(str::to_owned);
        } else if let Some(entry) = line.strip_prefix('\t') {
            if let Some(name) = entry
                .strip_prefix(device)
                .and_then(|l| l.strip_prefix("  "))
            {
                return (found, Some(name.to_owned()));
            }
        } else if !line.starts_with('#') && !line.is_empty() {
            break;
        }
    }
    (found, None)
}

/// `Intel UHD Graphics` out of `Intel Corporation` and `Raptor Lake-P [UHD Graphics]`.
fn friendly(vendor_id: &str, vendor: Option<&str>, device: Option<&str>) -> Option<String> {
    let maker = match vendor_id {
        "8086" => "Intel",
        "1002" => "AMD",
        "10de" => "NVIDIA",
        _ => {
            let vendor = vendor?;
            let end = [",", " Corporation", " Inc", " ["]
                .iter()
                .filter_map(|s| vendor.find(s))
                .min();
            &vendor[..end.unwrap_or(vendor.len())]
        }
    };
    let Some(device) = device else {
        return Some(format!("{maker} graphics"));
    };
    // The part in brackets is the name on the box.
    let model = device
        .rsplit_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map_or(device, |(inside, _)| inside);
    if model.starts_with(maker) {
        Some(model.to_owned())
    } else {
        Some(format!("{maker} {model}"))
    }
}

pub struct Card {
    /// `/sys/class/drm/cardN`.
    dir: PathBuf,
    driver: Option<String>,
    slot: String,
    name: String,
}

fn card_name(
    dir: &Path,
    slot: &str,
    driver: Option<&str>,
    udev: &Path,
    pci_ids: &[&Path],
) -> String {
    let id = |file: &str| {
        let id = text(dir.join("device").join(file))?;
        Some(id.trim_start_matches("0x").to_ascii_lowercase())
    };
    let named = id("vendor").zip(id("device")).and_then(|(vendor, device)| {
        let from_ids = pci_ids
            .iter()
            .find_map(|p| std::fs::File::open(p).ok())
            .map(|f| pci_names(std::io::BufReader::new(f), &vendor, &device))
            .unwrap_or_default();
        let record = text(udev.join(format!("+pci:{slot}"))).unwrap_or_default();
        let property = |key: &str| {
            record
                .lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .map(str::to_owned)
        };
        let maker = from_ids.0.or_else(|| property("E:ID_VENDOR_FROM_DATABASE"));
        let model = from_ids.1.or_else(|| property("E:ID_MODEL_FROM_DATABASE"));
        friendly(&vendor, maker.as_deref(), model.as_deref())
    });
    named.unwrap_or_else(|| match driver {
        Some(driver) => format!("{driver} graphics"),
        None => "Graphics".to_owned(),
    })
}

pub fn cards(drm: &Path, udev: &Path, pci_ids: &[&Path]) -> Vec<Card> {
    numbered(drm, "card")
        .into_iter()
        .filter_map(|card| {
            let dir = drm.join(card);
            let device = dir.join("device");
            let driver = std::fs::read_link(device.join("driver"))
                .ok()
                .and_then(|d| Some(d.file_name()?.to_str()?.to_owned()));
            if driver.as_deref().is_some_and(|d| VIRTUAL.contains(&d)) {
                return None;
            }
            let uevent = text(device.join("uevent")).unwrap_or_default();
            let slot = uevent
                .lines()
                .find_map(|l| l.strip_prefix("PCI_SLOT_NAME="))
                .unwrap_or("")
                .to_owned();
            let name = card_name(&dir, &slot, driver.as_deref(), udev, pci_ids);
            Some(Card {
                dir,
                driver,
                slot,
                name,
            })
        })
        .collect()
}

/// The first `hwmon` folder of a device.
fn hwmon(device: &Path) -> Option<PathBuf> {
    let dir = device.join("hwmon");
    Some(dir.join(numbered(&dir, "hwmon").first()?))
}

/// `(now, highest)` MHz from a `pp_dpm_sclk` table, where `*` marks the current step.
fn dpm_clocks(table: &str) -> (Option<f64>, Option<f64>) {
    let steps = table.lines().filter_map(|line| {
        let mut words = line.split_ascii_whitespace().skip(1);
        let mhz = words.next()?.to_ascii_lowercase();
        let mhz: f64 = mhz.strip_suffix("mhz")?.parse().ok()?;
        Some((mhz, words.next() == Some("*")))
    });
    steps.fold((None, None), |(now, max), (mhz, current)| {
        (
            if current { Some(mhz) } else { now },
            Some(max.map_or(mhz, |m: f64| m.max(mhz))),
        )
    })
}

impl Card {
    /// Whether the driver keeps no total, so it is added up from the processes.
    fn needs_usage(&self) -> bool {
        !self.dir.join("device/gpu_busy_percent").exists()
    }

    /// The driver's own total, when it keeps one.
    fn total(&self) -> Option<f64> {
        number::<f64>(self.dir.join("device/gpu_busy_percent")).filter(|&p| p <= 100.0)
    }

    /// Percent busy between two readings.
    pub fn busy(&self, then: &Usage, now: &Usage, elapsed: Duration) -> Option<f64> {
        self.total()
            .or_else(|| busy(then, now, &self.slot, elapsed))
    }

    /// `(now, highest)` MHz.
    fn clocks(&self, hwmon: Option<&Path>) -> (Option<f64>, Option<f64>) {
        let device = self.dir.join("device");
        let read = |path: PathBuf| number::<f64>(path).filter(|&v| v > 0.0);
        match self.driver.as_deref() {
            // The actual clock reads 0 while the card sleeps.
            Some("i915") => (
                read(self.dir.join("gt_act_freq_mhz"))
                    .or_else(|| read(self.dir.join("gt_cur_freq_mhz"))),
                read(self.dir.join("gt_max_freq_mhz")),
            ),
            Some("xe") => {
                let freq = device.join("tile0/gt0/freq0");
                (
                    read(freq.join("act_freq")).or_else(|| read(freq.join("cur_freq"))),
                    read(freq.join("max_freq")),
                )
            }
            _ => {
                let (now, max) = dpm_clocks(&text(device.join("pp_dpm_sclk")).unwrap_or_default());
                let hertz = hwmon.and_then(|h| read(h.join("freq1_input")));
                (now.or_else(|| hertz.map(|v| v / 1e6)), max)
            }
        }
    }

    pub fn read(&self, then: &Usage, now: &Usage, elapsed: Duration) -> Gpu {
        let device = self.dir.join("device");
        let hwmon = hwmon(&device);
        let sensor = |file: &str| number::<f64>(hwmon.as_ref()?.join(file));
        let total = self.total();
        let own = self
            .needs_usage()
            .then(|| busy(then, now, &self.slot, elapsed))
            .flatten();
        let mem_total = number::<u64>(device.join("mem_info_vram_total")).filter(|&v| v > 0);
        let clients = || now.iter().filter(|(key, _)| key.0 == self.slot);
        // For shared memory: a buffer two programs hold is counted by both.
        let resident = || {
            clients()
                .next()
                .is_some()
                .then(|| clients().map(|(_, c)| c.resident).sum())
        };
        let (mhz, max_mhz) = self.clocks(hwmon.as_deref());
        Gpu {
            name: self.name.clone(),
            driver: self.driver.clone(),
            busy_pct: total.or(own),
            own_only: total.is_none() && own.is_some(),
            mhz,
            max_mhz,
            mem_used: number(device.join("mem_info_vram_used")).or_else(resident),
            mem_total,
            engines: engines(then, now, &self.slot, elapsed),
            temp_c: sensor("temp1_input")
                .map(|v| v / 1000.0)
                .filter(|t| *t > 0.0 && *t < 125.0),
            watts: sensor("power1_average")
                .or_else(|| sensor("power1_input"))
                .map(|v| v / 1e6)
                .filter(|w| *w > 0.0 && *w < 1000.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Tree;
    use super::*;

    const I915: &str = "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t7\n\
        drm-pdev:\t0000:00:02.0\ndrm-total-system0:\t9 MiB\ndrm-resident-system0:\t2048 KiB\n\
        drm-resident-stolen-system0:\t0\ndrm-engine-render:\t1000 ns\n\
        drm-engine-video:\t400 ns\ndrm-engine-capacity-video:\t2\n";

    fn usage_of(texts: &[&str]) -> Usage {
        texts.iter().filter_map(|t| parse_fdinfo(t)).collect()
    }

    #[test]
    fn fdinfo_names_the_client_its_engines_and_its_memory() {
        let (key, client) = parse_fdinfo(I915).unwrap();
        assert_eq!(key, ("0000:00:02.0".to_owned(), 7));
        assert_eq!(client.resident, 2 << 20);
        assert_eq!(client.engines["render"].ns, 1000);
        assert_eq!(client.engines["video"].capacity, 2);
        assert_eq!(parse_fdinfo("pos:\t0\nflags:\t02\n"), None);
    }

    #[test]
    fn busy_is_the_busiest_engine_class() {
        let at = |id, render: u64, video: u64| {
            format!(
                "drm-client-id:\t{id}\ndrm-pdev:\tA\ndrm-engine-render:\t{render} ns\n\
                 drm-engine-video:\t{video} ns\ndrm-engine-capacity-video:\t2\n"
            )
        };
        let second = Duration::from_secs(1);
        let then = usage_of(&[&at(1, 0, 0), &at(2, 500_000_000, 0)]);
        let now = usage_of(&[
            &at(1, 100_000_000, 900_000_000),
            &at(2, 700_000_000, 0),
            // New since the last reading: its time cannot be placed.
            &at(3, 900_000_000, 0),
        ]);
        // Render did 30 % of the second; two video engines did 90 % of one.
        assert_eq!(busy(&then, &now, "A", second), Some(45.0));
        assert_eq!(busy(&then, &now, "B", second), None);
        // Counters that went backwards add nothing.
        assert_eq!(busy(&now, &then, "A", second), Some(0.0));
    }

    #[test]
    fn busy_from_cycles_compares_with_the_clock() {
        let at = |work: u64, clock: u64| {
            usage_of(&[&format!(
                "drm-client-id:\t1\ndrm-pdev:\tA\ndrm-cycles-rcs:\t{work}\n\
                 drm-total-cycles-rcs:\t{clock}\n"
            )])
        };
        let found = busy(&at(10, 1000), &at(60, 1200), "A", Duration::from_secs(1));
        assert_eq!(found, Some(25.0));
    }

    #[test]
    fn each_process_and_each_kind_of_engine_has_its_share() {
        let at = |id: u64, pid: u32, render: u64, video: u64| {
            let text = format!(
                "drm-client-id:\t{id}\ndrm-pdev:\tA\ndrm-engine-render:\t{render} ns\n\
                 drm-engine-video:\t{video} ns\ndrm-engine-video-enhance:\t0 ns\n"
            );
            let (key, mut client) = parse_fdinfo(&text).unwrap();
            client.pid = pid;
            (key, client)
        };
        let second = Duration::from_secs(1);
        let then = Usage::from([at(1, 10, 0, 0), at(2, 10, 0, 0), at(3, 20, 0, 0)]);
        let now = Usage::from([
            at(1, 10, 100_000_000, 400_000_000),
            at(2, 10, 200_000_000, 0),
            at(3, 20, 50_000_000, 0),
        ]);
        let processes = per_process(&then, &now, second);
        assert_eq!((processes[&10], processes[&20]), (40.0, 5.0));
        let kinds: Vec<_> = engines(&then, &now, "A", second)
            .into_iter()
            .map(|e| (e.kind, e.busy_pct))
            .collect();
        assert_eq!(
            kinds,
            [(EngineKind::Render, 35.0), (EngineKind::Video, 40.0)]
        );
        assert!(engines(&then, &now, "B", second).is_empty());
    }

    #[test]
    fn a_client_shared_by_two_descriptors_counts_once() {
        let tree = Tree::new("fdinfo", &[("12/fdinfo/3", I915), ("12/fdinfo/4", I915)]);
        tree.link("12/fd/3", "/dev/dri/renderD128");
        tree.link("12/fd/4", "/dev/dri/renderD128");
        tree.link("12/fd/5", "/dev/null");
        // SAFETY: getuid cannot fail.
        let me = unsafe { libc::getuid() };
        let mut holders = Holders::default();
        assert_eq!(holders.usage(tree.path(), me).len(), 1);
        assert_eq!(Holders::default().usage(tree.path(), me + 1).len(), 0);
        // Closed since the search: nothing to read, until the next one.
        std::fs::remove_dir_all(tree.path().join("12/fdinfo")).unwrap();
        assert_eq!(holders.usage(tree.path(), me).len(), 0);
    }

    const PCI_IDS: &str = "# comment\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\
        \t73ff  Navi 23 [Radeon RX 6600]\n8086  Intel Corporation\n\
        \ta721  Raptor Lake-P [UHD Graphics]\n\t\t1028 0cfb  Something else\n\
        9999  Example Corporation\n\tbeef  Plain Adapter\n";

    #[test]
    fn names_come_from_the_id_list() {
        let name = |vendor: &str, device: &str| {
            let (v, d) = pci_names(PCI_IDS.as_bytes(), vendor, device);
            friendly(vendor, v.as_deref(), d.as_deref())
        };
        assert_eq!(name("8086", "a721").as_deref(), Some("Intel UHD Graphics"));
        assert_eq!(name("1002", "73ff").as_deref(), Some("AMD Radeon RX 6600"));
        assert_eq!(
            name("9999", "beef").as_deref(),
            Some("Example Plain Adapter")
        );
        // A device the list does not know, under a vendor it does or does not.
        assert_eq!(name("8086", "beef").as_deref(), Some("Intel graphics"));
        assert_eq!(name("abcd", "beef"), None);
    }

    #[test]
    fn a_card_reports_what_its_driver_has() {
        let tree = Tree::new(
            "drm",
            &[
                ("card0/device/vendor", "0x1002\n"),
                ("card0/device/device", "0x73ff\n"),
                ("card0/device/uevent", "PCI_SLOT_NAME=0000:03:00.0\n"),
                ("card0/device/gpu_busy_percent", "37\n"),
                ("card0/device/mem_info_vram_used", "1000\n"),
                ("card0/device/mem_info_vram_total", "8000\n"),
                (
                    "card0/device/pp_dpm_sclk",
                    "0: 500Mhz\n1: 900Mhz *\n2: 2000Mhz\n",
                ),
                ("card0/device/hwmon/hwmon3/temp1_input", "45000\n"),
                ("card0/device/hwmon/hwmon3/power1_average", "12000000\n"),
                ("card0-DP-1/x", ""),
                ("card1/device/vendor", "0x8086\n"),
                ("card1/gt_act_freq_mhz", "0\n"),
                ("card1/gt_cur_freq_mhz", "300\n"),
                ("card1/gt_max_freq_mhz", "1250\n"),
                ("pci.ids", PCI_IDS),
            ],
        );
        tree.link("card0/device/driver", "../../drivers/amdgpu");
        tree.link("card1/device/driver", "../../drivers/i915");
        let ids = tree.path().join("pci.ids");
        let cards = cards(tree.path(), tree.path(), &[&ids]);
        let none = Usage::default();
        let read: Vec<Gpu> = cards
            .iter()
            .map(|c| c.read(&none, &none, Duration::from_secs(1)))
            .collect();
        assert_eq!(
            read[0],
            Gpu {
                name: "AMD Radeon RX 6600".into(),
                driver: Some("amdgpu".into()),
                busy_pct: Some(37.0),
                own_only: false,
                mhz: Some(900.0),
                max_mhz: Some(2000.0),
                mem_used: Some(1000),
                mem_total: Some(8000),
                temp_c: Some(45.0),
                watts: Some(12.0),
                engines: Vec::new(),
            }
        );
        // No processes and no sensors: only the clock.
        assert_eq!(
            read[1],
            Gpu {
                name: "i915 graphics".into(),
                driver: Some("i915".into()),
                mhz: Some(300.0),
                max_mhz: Some(1250.0),
                ..Gpu::default()
            }
        );
    }
}
