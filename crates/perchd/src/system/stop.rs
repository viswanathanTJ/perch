//! Stopping processes: SIGTERM now, SIGKILL after four seconds to what is left.

use super::group::label;
use super::procfs::Table;
use super::protect::{refusal, Me};
use perch_proto::{ProcId, StopOutcome, StopResult};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

const GRACE: Duration = Duration::from_secs(4);

/// A handle that stays bound to one process even if its PID is reused.
fn pidfd(pid: u32) -> io::Result<OwnedFd> {
    // SAFETY: the syscall takes two integers and returns a new descriptor or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened and nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

fn signal(process: &OwnedFd, signal: i32) -> io::Result<()> {
    // SAFETY: a live pidfd, a signal number, and no siginfo.
    let sent = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            process.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn gone_or_failed(e: io::Error) -> StopOutcome {
    if e.raw_os_error() == Some(libc::ESRCH) {
        StopOutcome::AlreadyGone
    } else {
        StopOutcome::Failed
    }
}

/// Whether `id` may be signalled, judged on a table read just now.
fn verdict(table: &Table, id: ProcId, me: Me, protected: &[String]) -> Result<(), StopOutcome> {
    let process = table
        .get(id.pid)
        .filter(|p| p.stat.start == id.start && p.stat.state != b'Z');
    let process = process.ok_or(StopOutcome::AlreadyGone)?;
    match refusal(table, process, me, protected) {
        Some(_) => Err(StopOutcome::Protected),
        None => Ok(()),
    }
}

pub fn stop(ids: &[ProcId], protected: &[String], log: Option<&Path>) -> Vec<StopResult> {
    // Handles first: the start time checked below is then that of the process they hold.
    let handles: Vec<_> = ids.iter().map(|id| pidfd(id.pid)).collect();
    let table = Table::read();
    let me = Me::current();
    // Every verdict before the first signal, as a dying parent moves its children.
    let verdicts: Vec<_> = ids
        .iter()
        .map(|&id| verdict(&table, id, me, protected))
        .collect();

    let mut signalled = Vec::new();
    let mut results = Vec::new();
    let mut entries = String::new();
    for ((&id, handle), verdict) in ids.iter().zip(handles).zip(verdicts) {
        let outcome = match (verdict, handle) {
            (Err(outcome), _) => outcome,
            (Ok(()), Err(e)) => gone_or_failed(e),
            (Ok(()), Ok(handle)) => match signal(&handle, libc::SIGTERM) {
                Ok(()) => {
                    signalled.push(handle);
                    StopOutcome::Signalled
                }
                Err(e) => gone_or_failed(e),
            },
        };
        entries.push_str(&entry(&table, id, outcome));
        results.push(StopResult { id, outcome });
    }

    if !signalled.is_empty() {
        let survivors = move || {
            std::thread::sleep(GRACE);
            for handle in &signalled {
                // Fails harmlessly for a process that has already gone.
                let _ = signal(handle, libc::SIGKILL);
            }
        };
        if let Err(e) = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(survivors)
        {
            eprintln!("perchd: cannot schedule SIGKILL: {e}");
        }
    }
    if let Some(path) = log {
        if let Err(e) = append(path, &entries) {
            eprintln!("perchd: cannot write {}: {e}", path.display());
        }
    }
    results
}

fn timestamp() -> String {
    let mut text = [0u8; 32];
    // SAFETY: `localtime_r` fills `parts`; `strftime` writes at most `text.len()` bytes.
    let length = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut parts);
        libc::strftime(
            text.as_mut_ptr().cast(),
            text.len(),
            c"%Y-%m-%dT%H:%M:%S%z".as_ptr(),
            &parts,
        )
    };
    String::from_utf8_lossy(&text[..length]).into_owned()
}

/// One log line. Only the name is kept, as command lines often carry secrets.
fn entry(table: &Table, id: ProcId, outcome: StopOutcome) -> String {
    let name = table
        .get(id.pid)
        .filter(|p| p.stat.start == id.start)
        .map(label)
        .unwrap_or_default();
    format!(
        "{} pid={} start={} name={name:?} {outcome:?}\n",
        timestamp(),
        id.pid,
        id.start
    )
}

fn append(path: &Path, entries: &str) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))?;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true).mode(0o600);
    options.open(path)?.write_all(entries.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::super::procfs::tests::{proc, table};
    use super::*;

    #[test]
    fn a_reused_pid_a_zombie_and_a_protected_process_are_refused() {
        let mut zombie = proc(8, 1, "x", &[]);
        zombie.stat.state = b'Z';
        let t = table([
            proc(7, 1, "sleep", &["sleep"]),
            zombie,
            proc(9, 1, "ssh-agent", &["ssh-agent"]),
        ]);
        let me = Me {
            pid: 900,
            uid: 1000,
        };
        let v = |pid, start| verdict(&t, ProcId { pid, start }, me, &[]);
        assert_eq!(v(7, 70), Ok(()));
        assert_eq!(v(7, 71), Err(StopOutcome::AlreadyGone));
        assert_eq!(v(8, 80), Err(StopOutcome::AlreadyGone));
        assert_eq!(v(9, 90), Err(StopOutcome::Protected));
        assert_eq!(v(10, 100), Err(StopOutcome::AlreadyGone));
    }
}
