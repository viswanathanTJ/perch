//! Drive health: the SMART log every NVMe drive keeps. SATA drives are left out, as
//! asking them takes a passthrough command whose answer differs between makers.

use perch_proto::DriveHealth;
use std::os::fd::AsRawFd;
use std::path::Path;

/// `struct nvme_admin_cmd` of `<linux/nvme_ioctl.h>`.
#[repr(C)]
#[derive(Default)]
struct AdminCommand {
    opcode: u8,
    flags: u8,
    reserved: u16,
    nsid: u32,
    cdw2: u32,
    cdw3: u32,
    metadata: u64,
    addr: u64,
    metadata_len: u32,
    data_len: u32,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
    timeout_ms: u32,
    result: u32,
}

/// `_IOWR('N', 0x41, struct nvme_admin_cmd)`.
const ADMIN_COMMAND: u32 =
    3 << 30 | (std::mem::size_of::<AdminCommand>() as u32) << 16 | (b'N' as u32) << 8 | 0x41;
const GET_LOG_PAGE: u8 = 0x02;
const SMART_LOG: u32 = 0x02;
const LOG_LENGTH: usize = 512;
/// The log of the whole controller rather than of one namespace.
const ALL_NAMESPACES: u32 = 0xffff_ffff;

/// Reads the SMART log. The command reads from the drive and changes nothing on it.
fn smart_log(device: &Path) -> Option<[u8; LOG_LENGTH]> {
    let file = std::fs::File::open(device).ok()?;
    let mut log = [0u8; LOG_LENGTH];
    let mut command = AdminCommand {
        opcode: GET_LOG_PAGE,
        nsid: ALL_NAMESPACES,
        addr: log.as_mut_ptr() as u64,
        data_len: LOG_LENGTH as u32,
        // The log's number, and how many 4-byte words less one.
        cdw10: SMART_LOG | (LOG_LENGTH as u32 / 4 - 1) << 16,
        timeout_ms: 2000,
        ..AdminCommand::default()
    };
    // SAFETY: the command points at `log` and gives its length, and both outlive the call.
    let status = unsafe { libc::ioctl(file.as_raw_fd(), ADMIN_COMMAND as _, &mut command) };
    // Above 0 is the drive refusing the command.
    (status == 0).then_some(log)
}

/// The fields of the log that are shown. `None` for a log nothing was written into.
fn health(name: String, log: &[u8; LOG_LENGTH]) -> Option<DriveHealth> {
    if log.iter().all(|&b| b == 0) {
        return None;
    }
    // Counters are 128 bits, little end first.
    let counter = |at: usize| {
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&log[at..at + 16]);
        u64::try_from(u128::from_le_bytes(bytes)).unwrap_or(u64::MAX)
    };
    // Bit 1 of the warning byte is the temperature, which passes; the others stay.
    let warnings = log[0] & !0b10;
    Some(DriveHealth {
        name,
        healthy: Some(warnings == 0),
        worn_pct: Some(u32::from(log[5])),
        power_on_hours: Some(counter(128)),
        // In thousands of 512-byte blocks.
        written: Some(counter(48).saturating_mul(512_000)),
        unsafe_shutdowns: Some(counter(144)),
        media_errors: Some(counter(160)),
    })
}

/// Every NVMe drive that answers. Without root none does.
pub fn drives(block: &Path, dev: &Path) -> Vec<DriveHealth> {
    let entries = std::fs::read_dir(block).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.starts_with("nvme"))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let log = smart_log(&dev.join(&name))?;
            health(name, &log)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_matches_the_kernel_header() {
        assert_eq!(std::mem::size_of::<AdminCommand>(), 72);
        assert_eq!(ADMIN_COMMAND, 0xC048_4E41);
    }

    #[test]
    fn the_log_is_read_at_its_offsets() {
        let mut log = [0u8; LOG_LENGTH];
        log[0] = 0b10;
        log[5] = 104;
        log[48..50].copy_from_slice(&1000u16.to_le_bytes());
        log[128..130].copy_from_slice(&4321u16.to_le_bytes());
        log[144] = 7;
        log[160] = 2;
        assert_eq!(
            health("nvme0n1".into(), &log),
            Some(DriveHealth {
                name: "nvme0n1".into(),
                healthy: Some(true),
                worn_pct: Some(104),
                power_on_hours: Some(4321),
                written: Some(512_000_000),
                unsafe_shutdowns: Some(7),
                media_errors: Some(2),
            })
        );
        // Spare space running out is the drive's verdict; huge counters do not wrap.
        log[0] = 0b01;
        log[48..64].fill(0xff);
        let worn = health("nvme0n1".into(), &log).unwrap();
        assert_eq!((worn.healthy, worn.written), (Some(false), Some(u64::MAX)));
        assert_eq!(health("nvme0n1".into(), &[0; LOG_LENGTH]), None);
    }

    #[test]
    fn a_drive_that_cannot_be_asked_is_left_out() {
        // Not a device at all, so the command fails as it would without the right to it.
        assert_eq!(smart_log(Path::new("/dev/null")), None);
        assert_eq!(smart_log(Path::new("/nonexistent")), None);
        assert_eq!(
            drives(Path::new("/nonexistent"), Path::new("/dev")),
            Vec::new()
        );
    }
}
