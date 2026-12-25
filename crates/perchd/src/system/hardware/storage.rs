//! Drives and mounted filesystems.

use super::{names, number, numbered, text};
use crate::system::totals::{self, SECTOR};
use perch_proto::{Drive, DriveKind, Filesystem};
use std::collections::HashMap;
use std::path::Path;

/// Bytes read and written, and milliseconds busy, since boot.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Count {
    read: u64,
    written: u64,
    busy_ms: u64,
}

pub fn counts(diskstats: &str) -> HashMap<String, Count> {
    totals::parse_diskstats(diskstats)
        .map(|d| {
            let count = Count {
                read: d.sectors_read * SECTOR,
                written: d.sectors_written * SECTOR,
                busy_ms: d.busy_ms,
            };
            (d.name.to_owned(), count)
        })
        .collect()
}

/// The drive's own temperature, from the NVMe controller or `drivetemp`.
fn temperature(device: &Path) -> Option<f64> {
    [device.join("hwmon"), device.to_path_buf()]
        .iter()
        .find_map(|dir| {
            numbered(dir, "hwmon")
                .iter()
                .find_map(|h| number::<f64>(dir.join(h).join("temp1_input")))
        })
        .map(|milli| milli / 1000.0)
        .filter(|t| *t > 0.0 && *t < 125.0)
}

pub fn drives(
    block: &Path,
    then: &HashMap<String, Count>,
    now: &HashMap<String, Count>,
    seconds: f64,
) -> Vec<Drive> {
    // Loop, zram, dm and md devices have no hardware behind them.
    let physical = totals::physical(block);
    names(block)
        .into_iter()
        .filter(|name| physical.contains(name))
        // Optical and floppy drives, and the boot areas of eMMC.
        .filter(|name| !["sr", "fd"].iter().any(|p| name.starts_with(p)) && !name.contains("boot"))
        .filter_map(|name| {
            let dir = block.join(&name);
            // An empty card reader has a device of size 0.
            let size = number::<u64>(dir.join("size")).filter(|&s| s > 0)? * SECTOR;
            let device = dir.join("device");
            let rotational = number::<u8>(dir.join("queue/rotational")) == Some(1);
            let usb = std::fs::canonicalize(&dir).is_ok_and(|p| {
                p.components()
                    .any(|c| c.as_os_str().to_string_lossy().starts_with("usb"))
            });
            let kind = if name.starts_with("nvme") {
                DriveKind::Nvme
            } else if rotational {
                DriveKind::Hdd
            } else {
                DriveKind::Ssd
            };
            let count = now.get(&name).copied().unwrap_or_default();
            let old = then.get(&name).copied().unwrap_or(count);
            let rate = |new: u64, old: u64| new.saturating_sub(old) as f64 / seconds;
            Some(Drive {
                model: text(device.join("model")).or_else(|| text(device.join("name"))),
                kind,
                size,
                removable: usb || number::<u8>(dir.join("removable")) == Some(1),
                read: rate(count.read, old.read),
                write: rate(count.written, old.written),
                read_total: count.read,
                write_total: count.written,
                busy_pct: (rate(count.busy_ms, old.busy_ms) / 10.0).min(100.0),
                temp_c: temperature(&device),
                name,
            })
        })
        .collect()
}

/// One entry per device, as the disk totals count them.
pub fn filesystems(mounts: &str) -> Vec<Filesystem> {
    totals::real_mounts(mounts)
        .into_iter()
        .filter_map(|(mount, kind)| {
            let (total, used) = totals::filesystem_size(&mount).filter(|s| s.0 > 0)?;
            Some(Filesystem {
                mount,
                kind,
                total,
                used,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::Tree;
    use super::*;

    #[test]
    fn drives_leave_out_virtual_devices_and_rates_need_two_readings() {
        let tree = Tree::new(
            "block",
            &[
                ("nvme0n1/size", "1000\n"),
                ("nvme0n1/device/model", "Example NVMe  \n"),
                ("nvme0n1/device/hwmon2/temp1_input", "41000\n"),
                ("nvme0n1/queue/rotational", "0\n"),
                ("sda/size", "2000\n"),
                ("sda/removable", "1\n"),
                ("sda/queue/rotational", "1\n"),
                ("sda/device/hwmon/hwmon0/temp1_input", "0\n"),
                ("sdb/size", "0\n"),
                ("sdb/device/x", ""),
                ("sr0/size", "9\n"),
                ("sr0/device/x", ""),
                ("fd0/size", "8\n"),
                ("fd0/device/x", ""),
                ("zram0/size", "9\n"),
                ("loop0/size", "9\n"),
                ("dm-0/size", "9\n"),
            ],
        );
        let line = |name: &str, read: u64, written: u64, busy: u64| {
            format!("8 0 {name} 1 0 {read} 0 1 0 {written} 0 0 {busy} 0\n")
        };
        let then = counts(&line("nvme0n1", 100, 200, 1000));
        let now = counts(&(line("nvme0n1", 300, 200, 1500) + &line("sda", 8, 8, 8)));
        let found = drives(tree.path(), &then, &now, 2.0);
        let names: Vec<&str> = found.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["nvme0n1", "sda"]);
        assert_eq!(
            found[0],
            Drive {
                name: "nvme0n1".into(),
                model: Some("Example NVMe".into()),
                kind: DriveKind::Nvme,
                size: 512_000,
                removable: false,
                read: 51_200.0,
                write: 0.0,
                read_total: 153_600,
                write_total: 102_400,
                busy_pct: 25.0,
                temp_c: Some(41.0),
            }
        );
        // Not in the earlier reading, and a temperature of 0 means there is none.
        let sda = &found[1];
        assert_eq!((sda.kind, sda.removable), (DriveKind::Hdd, true));
        assert_eq!((sda.read, sda.busy_pct, sda.temp_c), (0.0, 0.0, None));
    }

    #[test]
    fn filesystems_carry_their_type() {
        let found = filesystems("/dev/nvme0n1p2 / ext4 rw 0 0\ntmpfs /tmp tmpfs rw 0 0\n");
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].mount.as_str(), found[0].kind.as_str()),
            ("/", "ext4")
        );
        assert!(found[0].total >= found[0].used);
    }
}
