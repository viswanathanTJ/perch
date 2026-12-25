//! The machine, its processor and its memory modules.

use super::{names, number, numbered, text};
use perch_proto::{CpuInfo, MemoryInfo, SystemInfo};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// What firmware writes when the maker did not fill a field in.
const PLACEHOLDERS: &[&str] = &[
    "to be filled by o.e.m.",
    "system manufacturer",
    "system product name",
    "system version",
    "default string",
    "not applicable",
    "not specified",
    "unknown",
    "none",
    "other",
    "oem",
    "<out of spec>",
];

/// `value` unless it says nothing.
fn meant(value: &str) -> Option<&str> {
    let value = value.trim();
    let filler = value.is_empty() || PLACEHOLDERS.contains(&value.to_ascii_lowercase().as_str());
    (!filler).then_some(value)
}

/// `Dell Inc.` is Dell to everyone else.
fn short_maker(vendor: &str) -> &str {
    const SUFFIXES: &[&str] = &[
        " computer inc.",
        " technologies",
        " corporation",
        " co., ltd.",
        " co.,ltd.",
        ", inc.",
        " inc.",
        " inc",
        " ltd.",
        " corp.",
    ];
    let mut name = vendor.trim();
    while let Some(suffix) = SUFFIXES.iter().find(|s| {
        name.len() > s.len()
            && name.is_char_boundary(name.len() - s.len())
            && name[name.len() - s.len()..].eq_ignore_ascii_case(s)
    }) {
        name = name[..name.len() - suffix.len()].trim_end();
    }
    name
}

/// Maker and model, from the three DMI fields anyone may read.
fn maker_model(vendor: &str, product: &str, version: &str) -> Option<String> {
    let vendor = meant(vendor).map(short_maker);
    // Lenovo puts the type number in the product name and the model in the version.
    let product = match vendor {
        Some(v) if v.eq_ignore_ascii_case("lenovo") => meant(version).or_else(|| meant(product)),
        _ => meant(product),
    }?;
    match vendor {
        Some(vendor)
            if !product
                .to_ascii_lowercase()
                .starts_with(&vendor.to_ascii_lowercase()) =>
        {
            Some(format!("{vendor} {product}"))
        }
        _ => Some(product.to_owned()),
    }
}

/// `PRETTY_NAME` from an os-release file.
fn os_name(os_release: &str) -> Option<String> {
    let value = os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))?;
    Some(value.trim_matches(['"', '\'']).to_owned()).filter(|v| !v.is_empty())
}

pub fn system(root: &Path) -> SystemInfo {
    let dmi = |field: &str| text(root.join("sys/class/dmi/id").join(field)).unwrap_or_default();
    let kernel = |field: &str| text(root.join("proc/sys/kernel").join(field)).unwrap_or_default();
    let model = maker_model(
        &dmi("sys_vendor"),
        &dmi("product_name"),
        &dmi("product_version"),
    )
    // Home-built machines fill in only the board.
    .or_else(|| maker_model(&dmi("board_vendor"), &dmi("board_name"), ""));
    let os = ["etc/os-release", "usr/lib/os-release"]
        .iter()
        .find_map(|p| os_name(&text(root.join(p))?));
    SystemInfo {
        hostname: kernel("hostname"),
        model,
        os: os.unwrap_or_else(|| "Linux".to_owned()),
        kernel: kernel("osrelease"),
        uptime: 0,
    }
}

/// The value of the first `key : value` line of `/proc/cpuinfo`.
fn cpuinfo_field<'a>(cpuinfo: &'a str, key: &str) -> Option<&'a str> {
    cpuinfo.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        (name.trim_end() == key).then(|| value.trim())
    })
}

/// The model name without the trade mark signs and doubled spaces.
fn cpu_model(cpuinfo: &str) -> Option<String> {
    let name = cpuinfo_field(cpuinfo, "model name")?
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("(tm)", "");
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

fn virtualization(cpuinfo: &str) -> Option<String> {
    let flags = cpuinfo_field(cpuinfo, "flags")?;
    flags.split_ascii_whitespace().find_map(|flag| match flag {
        "vmx" => Some("VT-x".to_owned()),
        "svm" => Some("AMD-V".to_owned()),
        _ => None,
    })
}

/// `12288K` in bytes.
fn cache_size(size: &str) -> Option<u64> {
    let (digits, unit) = size.split_at(size.find(|c: char| !c.is_ascii_digit())?);
    let unit = match unit {
        "K" => 1 << 10,
        "M" => 1 << 20,
        _ => return None,
    };
    Some(digits.parse::<u64>().ok()? * unit)
}

/// The part of [`CpuInfo`] that stays the same.
pub fn cpu(proc: &Path, sys: &Path) -> CpuInfo {
    let cpuinfo = text(proc.join("cpuinfo")).unwrap_or_default();
    let base = sys.join("devices/system/cpu");
    let mut packages = HashSet::new();
    let mut cores = HashSet::new();
    let mut l3: HashMap<String, u64> = HashMap::new();
    let mut max_khz: Option<u64> = None;
    for cpu in numbered(&base, "cpu") {
        let dir = base.join(cpu);
        let topology = |f: &str| number::<i64>(dir.join("topology").join(f));
        if let (Some(package), Some(core)) = (topology("physical_package_id"), topology("core_id"))
        {
            packages.insert(package);
            cores.insert((package, topology("die_id"), core));
        }
        for index in numbered(&dir.join("cache"), "index") {
            let cache = dir.join("cache").join(index);
            if number::<u32>(cache.join("level")) != Some(3) {
                continue;
            }
            // Listed under every CPU that shares it.
            if let (Some(shared), Some(size)) = (
                text(cache.join("shared_cpu_list")),
                text(cache.join("size")).and_then(|s| cache_size(&s)),
            ) {
                l3.insert(shared, size);
            }
        }
        max_khz = max_khz.max(number(dir.join("cpufreq/cpuinfo_max_freq")));
    }
    let count = |n: usize| (n > 0).then_some(n as u32);
    CpuInfo {
        model: cpu_model(&cpuinfo),
        architecture: std::env::consts::ARCH.to_owned(),
        sockets: count(packages.len()),
        cores: count(cores.len()),
        max_mhz: max_khz.map(|khz| khz as f64 / 1000.0),
        l3_cache: (!l3.is_empty()).then(|| l3.values().sum()),
        virtualization: virtualization(&cpuinfo),
        ..CpuInfo::default()
    }
}

/// The average clock across the logical CPUs now.
pub fn current_mhz(base: &Path) -> Option<f64> {
    let khz: Vec<u64> = names(base)
        .iter()
        .filter_map(|cpu| number(base.join(cpu).join("cpufreq/scaling_cur_freq")))
        .collect();
    (!khz.is_empty()).then(|| khz.iter().sum::<u64>() as f64 / khz.len() as f64 / 1000.0)
}

/// Memory modules, from the properties udev's `dmi:id` record keeps. The firmware table
/// itself is for root only.
pub fn memory(udev: &str) -> MemoryInfo {
    let properties: HashMap<&str, &str> = udev
        .lines()
        .filter_map(|l| l.strip_prefix("E:")?.split_once('='))
        .collect();
    let get = |key: &str| properties.get(key).copied();
    let slots: Vec<u32> = {
        let mut slots: Vec<u32> = properties
            .keys()
            .filter_map(|k| {
                let rest = k.strip_prefix("MEMORY_DEVICE_")?;
                rest.split_once('_')?.0.parse().ok()
            })
            .collect();
        slots.sort_unstable();
        slots.dedup();
        slots
    };
    let field = |slot: u32, name: &str| get(&format!("MEMORY_DEVICE_{slot}_{name}"));
    // An empty slot says `PRESENT=0`; a filled one has a size and no such line.
    let filled: Vec<u32> = slots
        .iter()
        .copied()
        .filter(|&n| {
            field(n, "PRESENT") != Some("0")
                && field(n, "SIZE")
                    .and_then(|s| s.parse::<u64>().ok())
                    .is_some_and(|s| s > 0)
        })
        .collect();
    let first = |name: &str| {
        filled
            .iter()
            .find_map(|&n| field(n, name).and_then(meant))
            .map(str::to_owned)
    };
    let total = get("MEMORY_ARRAY_NUM_DEVICES")
        .and_then(|v| v.parse().ok())
        .or_else(|| (!slots.is_empty()).then_some(slots.len() as u32));
    MemoryInfo {
        slots_used: (!slots.is_empty()).then_some(filled.len() as u32),
        slots_total: total,
        speed_mts: first("CONFIGURED_SPEED_MTS")
            .or_else(|| first("SPEED_MTS"))
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0),
        form_factor: first("FORM_FACTOR"),
        kind: first("TYPE"),
        type_detail: first("TYPE_DETAIL"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Tree;
    use super::*;

    #[test]
    fn makers_are_short_and_placeholders_are_dropped() {
        let of = maker_model;
        assert_eq!(
            of("Example Inc.", "Book 14", ""),
            Some("Example Book 14".into())
        );
        assert_eq!(
            of("Example Corporation", "Example Desk", ""),
            Some("Example Desk".into())
        );
        assert_eq!(
            of("LENOVO", "20AB00CD", "ThinkPad X1"),
            Some("LENOVO ThinkPad X1".into())
        );
        assert_eq!(
            of("To Be Filled By O.E.M.", "System Product Name", ""),
            None
        );
    }

    #[test]
    fn a_system_is_read_from_its_files_and_missing_ones_stay_empty() {
        let tree = Tree::new(
            "system",
            &[
                ("sys/class/dmi/id/sys_vendor", "System manufacturer\n"),
                ("sys/class/dmi/id/board_vendor", "Example Inc.\n"),
                ("sys/class/dmi/id/board_name", "B1\n"),
                ("usr/lib/os-release", "NAME=x\nPRETTY_NAME=\"Example 1\"\n"),
                ("proc/sys/kernel/hostname", "box\n"),
            ],
        );
        let info = system(tree.path());
        assert_eq!(info.model.as_deref(), Some("Example B1"));
        assert_eq!(
            (info.os.as_str(), info.hostname.as_str()),
            ("Example 1", "box")
        );
        assert_eq!(info.kernel, "");
        let empty = system(Path::new("/nonexistent"));
        assert_eq!((empty.model, empty.os.as_str()), (None, "Linux"));
    }

    #[test]
    fn a_processor_is_counted_by_cores_and_caches_once() {
        let mut files = vec![(
            "proc/cpuinfo".to_owned(),
            "processor\t: 0\nmodel name\t: Example(R) Core(TM)  i5\nflags\t\t: fpu vmx sse\n"
                .to_owned(),
        )];
        // Two cores of two threads each, sharing one cache.
        for (cpu, core) in [(0, 0), (1, 0), (2, 1), (3, 1)] {
            let dir = format!("sys/devices/system/cpu/cpu{cpu}");
            for (file, value) in [
                ("topology/physical_package_id", "0".to_owned()),
                ("topology/core_id", core.to_string()),
                ("cache/index3/level", "3".to_owned()),
                ("cache/index3/size", "12288K".to_owned()),
                ("cache/index3/shared_cpu_list", "0-3".to_owned()),
                ("cpufreq/cpuinfo_max_freq", format!("{}000", 4000 + cpu)),
                ("cpufreq/scaling_cur_freq", format!("{}000", 1000 + cpu)),
            ] {
                files.push((format!("{dir}/{file}"), value));
            }
        }
        let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&a[..], &b[..])).collect();
        let tree = Tree::new("cpu", &files);
        let info = cpu(&tree.path().join("proc"), &tree.path().join("sys"));
        assert_eq!(info.model.as_deref(), Some("Example Core i5"));
        assert_eq!((info.sockets, info.cores), (Some(1), Some(2)));
        assert_eq!(info.l3_cache, Some(12 << 20));
        assert_eq!(info.max_mhz, Some(4003.0));
        assert_eq!(info.virtualization.as_deref(), Some("VT-x"));
        let base = tree.path().join("sys/devices/system/cpu");
        assert_eq!(current_mhz(&base), Some(1001.5));
        assert_eq!(current_mhz(Path::new("/nonexistent")), None);
    }

    #[test]
    fn memory_counts_filled_slots_only() {
        let udev = "E:MEMORY_ARRAY_NUM_DEVICES=2\n\
            E:MEMORY_DEVICE_0_PRESENT=0\n\
            E:MEMORY_DEVICE_0_TYPE=Unknown\n\
            E:MEMORY_DEVICE_0_FORM_FACTOR=Unknown\n\
            E:MEMORY_DEVICE_1_SIZE=17179869184\n\
            E:MEMORY_DEVICE_1_TYPE=DDR5\n\
            E:MEMORY_DEVICE_1_TYPE_DETAIL=None\n\
            E:MEMORY_DEVICE_1_FORM_FACTOR=SODIMM\n\
            E:MEMORY_DEVICE_1_SPEED_MTS=5600\n\
            E:MEMORY_DEVICE_1_CONFIGURED_SPEED_MTS=5200\n";
        assert_eq!(
            memory(udev),
            MemoryInfo {
                slots_used: Some(1),
                slots_total: Some(2),
                speed_mts: Some(5200),
                form_factor: Some("SODIMM".into()),
                kind: Some("DDR5".into()),
                type_detail: None,
            }
        );
        assert_eq!(memory(""), MemoryInfo::default());
    }
}
