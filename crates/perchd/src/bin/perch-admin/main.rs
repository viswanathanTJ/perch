//! `perch-admin`: what only root may read, for the window to show. It is started through
//! `pkexec`, writes one [`AdminReading`] as a line of JSON for every line it reads, and
//! ends when its input does. It only reads: it takes no arguments, opens no path it is
//! given and starts no other program.

mod processes;
mod rapl;
mod smart;

/// The `/proc` readers it shares with `perchd`, compiled in rather than exposed.
#[path = "../../system"]
mod system {
    #![allow(dead_code)]
    pub mod netlink;
    pub mod procfs;
    pub mod real_memory;
}

use perch_proto::AdminReading;
use std::io::{Read, Write};
use std::path::Path;

/// The user `pkexec` was called by, whose processes `perchd` already reports. `own` when
/// it was not started by `pkexec`, and `None` for anything but a plain number.
fn invoking_user(variable: Option<&std::ffi::OsStr>, own: u32) -> Option<u32> {
    let Some(value) = variable else {
        return Some(own);
    };
    let digits = value.to_str()?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // `u32::MAX` is how the kernel says "no user".
    digits.parse().ok().filter(|&uid| uid != u32::MAX)
}

struct Readers {
    energy: rapl::Meter,
    processes: processes::Watch,
}

impl Readers {
    fn read(&mut self) -> AdminReading {
        AdminReading {
            cpu_watts: self.energy.watts(Path::new("/sys/class/powercap")),
            drives: smart::drives(Path::new("/sys/block"), Path::new("/dev")),
            processes: self.processes.read(),
        }
    }
}

/// One line out for every line in. What the lines say is not looked at, and nothing of
/// them is kept, however long they are.
fn serve(
    mut input: impl Read,
    mut output: impl Write,
    mut read: impl FnMut() -> AdminReading,
) -> std::io::Result<()> {
    let mut buf = [0u8; 256];
    loop {
        let got = match input.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(got) => got,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        for _ in buf[..got].iter().filter(|&&b| b == b'\n') {
            let mut line = serde_json::to_vec(&read())?;
            line.push(b'\n');
            output.write_all(&line)?;
            output.flush()?;
        }
    }
}

fn main() {
    if std::env::args_os().len() > 1 {
        eprintln!("usage: perch-admin, with no arguments");
        std::process::exit(2);
    }
    // SAFETY: getuid cannot fail.
    let own = unsafe { libc::getuid() };
    let Some(user) = invoking_user(std::env::var_os("PKEXEC_UID").as_deref(), own) else {
        eprintln!("perch-admin: PKEXEC_UID is not a user id");
        std::process::exit(2);
    };
    let mut readers = Readers {
        energy: rapl::Meter::default(),
        processes: processes::Watch::new(user),
    };
    // A closed pipe is the window leaving, which is how this is meant to end.
    let _ = serve(std::io::stdin().lock(), std::io::stdout().lock(), || {
        readers.read()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn the_invoking_user_is_parsed_strictly() {
        let of = |v: &str| invoking_user(Some(OsStr::new(v)), 7);
        assert_eq!(invoking_user(None, 7), Some(7));
        assert_eq!(of("1000"), Some(1000));
        assert_eq!(of("0"), Some(0));
        for bad in [
            "",
            " 1000",
            "1000 ",
            "+1000",
            "-1",
            "0x10",
            "1e3",
            "4294967295",
            "4294967296",
        ] {
            assert_eq!(of(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_line_is_answered_for_every_line_until_the_input_ends() {
        let long = "x".repeat(100_000);
        let input = format!("\n{long}\nsecond\nno newline");
        let mut output = Vec::new();
        let mut asked = 0;
        serve(input.as_bytes(), &mut output, || {
            asked += 1;
            AdminReading::default()
        })
        .unwrap();
        assert_eq!(asked, 3);
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 3);
        for line in text.lines() {
            let reading: AdminReading = serde_json::from_str(line).unwrap();
            assert_eq!(reading, AdminReading::default());
        }
    }
}
