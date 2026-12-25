mod backend;
mod mock;
mod service;
mod system;

use backend::Backend;
use std::sync::Arc;

const USAGE: &str = "usage: perchd [--mock | --purge | --version]";

fn main() {
    // One malloc arena: the threads here rarely allocate at the same time, and each arena costs RSS.
    // Large buffers, such as replies, are given back as soon as they are freed: left to
    // itself glibc would raise the size from which it does that, and keep them.
    #[cfg(target_env = "gnu")]
    // SAFETY: called before any thread is started.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 1);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let backend: Arc<dyn Backend> = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => Arc::new(system::System::new()),
        ["--mock"] => Arc::new(mock::Mock::default()),
        ["--purge"] => return exit_on_error(system::purge()),
        ["--version"] => return println!("perchd {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    exit_on_error(service::run(backend));
}

fn exit_on_error<E: std::fmt::Display>(result: Result<(), E>) {
    if let Err(e) = result {
        eprintln!("perchd: {e}");
        std::process::exit(1);
    }
}
