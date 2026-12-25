//! Runs the real daemon on a private session bus and stops processes this test spawned,
//! and no others. That bus stands in for the system bus too, with a logind of the
//! test's own, so nothing is ever inhibited for real.

use perch_proto::*;
use std::io::Read;
use std::net::TcpListener;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const INSIDE: &str = "PERCHD_TEST_DIR";

#[test]
fn daemon_on_a_private_bus() {
    let Some(dir) = std::env::var_os(INSIDE).map(PathBuf::from) else {
        return relaunch_on_private_bus();
    };
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
    let login = Login::default();
    let _logind = serve(
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        login.clone(),
    );
    let mut daemon = Owned(
        Command::new(env!("CARGO_BIN_EXE_perchd"))
            .env("DBUS_SYSTEM_BUS_ADDRESS", address)
            // The idle rules run this many times faster, for `says_how_long_apps_are_idle`.
            .env("PERCH_TEST_PACE", "150")
            .spawn()
            .unwrap(),
    );
    let bus = zbus::blocking::Connection::session().unwrap();
    wait_for_name(&bus);

    let second = Command::new(env!("CARGO_BIN_EXE_perchd")).output().unwrap();
    assert_eq!(second.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&second.stderr).contains("already running"));

    let announced = config_announcements(&bus);
    config_round_trip(&bus, &dir);
    external_edits_are_announced_once(&bus, &dir, &announced);
    stops_only_what_it_may(&bus, &dir);
    lists_listening_ports(&bus);
    draws_its_history(&bus);
    says_how_long_apps_are_idle(&bus);
    keeps_awake(&bus, &login);
    set_awake(&bus, r#"{"minutes":null,"screen":false}"#);
    daemon.0.kill().unwrap();
    daemon.0.wait().unwrap();
    // Released when perchd ends, the one held when it was killed too.
    login.assert_held(&[false, false]);
}

/// Stands in for logind: each `Inhibit` hands out one end of a pipe.
#[derive(Default, Clone)]
struct Login(Arc<Mutex<Vec<UnixStream>>>);

#[zbus::interface(name = "org.freedesktop.login1.Manager")]
impl Login {
    fn inhibit(&self, what: &str, _who: &str, _why: &str, _mode: &str) -> zbus::zvariant::OwnedFd {
        assert_eq!(what, "sleep:idle");
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        self.0.lock().unwrap().push(ours);
        std::os::fd::OwnedFd::from(theirs).into()
    }
}

impl Login {
    /// Which of the holds handed out are still held.
    fn held(&self) -> Vec<bool> {
        let still = |mut s: &UnixStream| match s.read(&mut [0]) {
            Ok(read) => read > 0,
            Err(e) => e.kind() == std::io::ErrorKind::WouldBlock,
        };
        self.0.lock().unwrap().iter().map(still).collect()
    }

    /// Waits a moment for the holds to be as wanted: the other side closes its own copy
    /// of a descriptor a little after sending it.
    fn assert_held(&self, want: &[bool]) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while self.held() != want && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(self.held(), want);
    }
}

fn serve<I: zbus::object_server::Interface>(
    name: &str,
    path: &str,
    object: I,
) -> zbus::blocking::Connection {
    zbus::blocking::connection::Builder::session()
        .unwrap()
        .serve_at(path, object)
        .unwrap()
        .name(name)
        .unwrap()
        .build()
        .unwrap()
}

fn set_awake(bus: &zbus::blocking::Connection, request: &str) {
    bus.call_method(
        Some(BUS_NAME),
        OBJECT_PATH,
        Some(BUS_NAME),
        "SetAwake",
        &request,
    )
    .unwrap();
}

/// What `Totals` says once a refresh has passed.
fn wait_for_awake(bus: &zbus::blocking::Connection, want: impl Fn(Option<Awake>) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let totals: Totals = serde_json::from_str(&call(bus, "GetTotals", &())).unwrap();
        if want(totals.awake) {
            return;
        }
        assert!(Instant::now() < end, "Totals.awake is {:?}", totals.awake);
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn keeps_awake(bus: &zbus::blocking::Connection, login: &Login) {
    set_awake(bus, r#"{"minutes":5,"screen":false}"#);
    login.assert_held(&[true]);
    wait_for_awake(bus, |a| a.is_some_and(|a| a.until.is_some() && !a.screen));
    set_awake(bus, "null");
    login.assert_held(&[false]);
    wait_for_awake(bus, |a| a.is_none());
}

fn lists_listening_ports(bus: &zbus::blocking::Connection) {
    let mut listeners = vec![TcpListener::bind("127.0.0.1:0").unwrap()];
    // Not every machine has IPv6.
    listeners.extend(TcpListener::bind("[::1]:0").ok());
    // A scan from just before the sockets were opened may still be answering.
    std::thread::sleep(Duration::from_millis(1100));
    let apps: AppList = serde_json::from_str(&call(bus, "GetApps", &())).unwrap();
    let me = id_of(std::process::id());
    let mine = apps
        .apps
        .iter()
        .find(|a| a.processes.iter().any(|p| p.id == me))
        .unwrap();
    for listener in &listeners {
        let port = listener.local_addr().unwrap().port();
        assert!(mine.ports.contains(&port), "{port} in {:?}", mine.ports);
    }
    assert!(
        mine.ports.windows(2).all(|p| p[0] < p[1]),
        "{:?}",
        mine.ports
    );
}

fn draws_its_history(bus: &zbus::blocking::Connection) {
    let history: History = serde_json::from_str(&call(bus, "GetHistory", &"five-minutes")).unwrap();
    let totals: Totals = serde_json::from_str(&call(bus, "GetTotals", &())).unwrap();
    assert_eq!(history.cpu.len(), HISTORY_POINTS);
    assert_eq!(history.threads.len(), totals.cpu.cores as usize);
    assert!(history.end_ms > 0 && history.mem_used.iter().any(Option::is_some));
    assert_eq!(history.cpu[0], None, "nothing from before it started");
    let used = |a: &AppHistory| a.memory.iter().flatten().any(|&m| m > 0.0);
    assert!(history.apps.iter().any(used));
}

/// A process left to itself, outside this test's own tree, and so an app of its own.
struct Orphan(libc::pid_t);

impl Orphan {
    fn spawn(script: &str) -> Orphan {
        let run = format!("{script} >/dev/null 2>&1 & echo $!");
        let out = Command::new("sh").args(["-c", &run]).output().unwrap();
        Orphan(String::from_utf8_lossy(&out.stdout).trim().parse().unwrap())
    }
}

impl Drop for Orphan {
    fn drop(&mut self) {
        // SAFETY: the PID is that of a process this test started.
        unsafe { libc::kill(self.0, libc::SIGKILL) };
    }
}

fn says_how_long_apps_are_idle(bus: &zbus::blocking::Connection) {
    // Ends by itself should the test be killed.
    let still = Orphan::spawn("exec sleep 120");
    let busy = Orphan::spawn("exec sh -c 'i=0; while [ $i -lt 100000000 ]; do i=$((i+1)); done'");
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let list: AppList = serde_json::from_str(&call(bus, "GetApps", &())).unwrap();
        let of = |orphan: &Orphan| {
            let pid = orphan.0 as u32;
            let mut apps = list.apps.iter();
            apps.find(|a| a.processes.first().is_some_and(|p| p.id.pid == pid))
        };
        if let (Some(still), Some(busy)) = (of(&still), of(&busy)) {
            assert_eq!(busy.idle_for, None, "{} is working", busy.name);
            // Watched for two of the test's shortened samples, and quiet in them.
            if still.idle_for.is_some_and(|quiet| quiet >= 4) {
                return;
            }
        }
        assert!(Instant::now() < end, "never said to be idle");
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn relaunch_on_private_bus() {
    let dir = std::env::temp_dir().join(format!("perchd-it-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let status = Command::new("dbus-run-session")
        .arg("--")
        .arg(std::env::current_exe().unwrap())
        .args(["daemon_on_a_private_bus", "--exact", "--nocapture"])
        .env(INSIDE, &dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .status();
    let _ = std::fs::remove_dir_all(&dir);
    match status {
        Ok(status) => assert!(status.success()),
        Err(e) => eprintln!("skipped: dbus-run-session: {e}"),
    }
}

/// A process this test started, killed when the test ends however it ends.
struct Owned(Child);

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Owned {
    fn spawn(program: impl AsRef<Path>, args: &[&str]) -> Owned {
        let mut command = Command::new(program.as_ref());
        command.args(args).stdout(Stdio::null()).process_group(0);
        Owned(command.spawn().unwrap())
    }

    fn id(&self) -> ProcId {
        id_of(self.0.id())
    }

    fn signal_that_ended_it(&mut self, within: Duration) -> Option<i32> {
        let end = Instant::now() + within;
        while Instant::now() < end {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status.signal();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    fn alive(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

fn id_of(pid: u32) -> ProcId {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let start = stat[stat.rfind(')').unwrap() + 2..]
        .split(' ')
        .nth(19)
        .unwrap()
        .parse()
        .unwrap();
    ProcId { pid, start }
}

fn call<B>(bus: &zbus::blocking::Connection, method: &str, body: &B) -> String
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let reply = bus
        .call_method(Some(BUS_NAME), OBJECT_PATH, Some(BUS_NAME), method, body)
        .unwrap();
    reply.body().deserialize::<String>().unwrap()
}

fn wait_for_name(bus: &zbus::blocking::Connection) {
    let end = Instant::now() + Duration::from_secs(10);
    while bus
        .call_method(
            Some(BUS_NAME),
            OBJECT_PATH,
            Some(BUS_NAME),
            "GetTotals",
            &(),
        )
        .is_err()
    {
        assert!(Instant::now() < end, "perchd never took the bus name");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn set_config(bus: &zbus::blocking::Connection, config: &Config) {
    let text = serde_json::to_string(config).unwrap();
    bus.call_method(
        Some(BUS_NAME),
        OBJECT_PATH,
        Some(BUS_NAME),
        "SetConfig",
        &text,
    )
    .unwrap();
}

fn config_round_trip(bus: &zbus::blocking::Connection, dir: &Path) {
    let totals: Totals = serde_json::from_str(&call(bus, "GetTotals", &())).unwrap();
    assert!(totals.mem_total > 0 && totals.cpu.cores > 0 && totals.disk_total > 0);

    // Probing is off so that the test sends nothing over the network.
    let mut config: Config = serde_json::from_str(&call(bus, "GetConfig", &())).unwrap();
    config.probe.enabled = false;
    config.protected = vec!["perch-guarded".into()];
    set_config(bus, &config);
    let saved = std::fs::read_to_string(dir.join("config/perch/config.toml")).unwrap();
    assert!(saved.contains("perch-guarded"), "{saved}");
}

/// Each `ConfigChanged` signal, as it arrives.
fn config_announcements(bus: &zbus::blocking::Connection) -> Receiver<Config> {
    let proxy = zbus::blocking::Proxy::new(bus, BUS_NAME, OBJECT_PATH, BUS_NAME).unwrap();
    let signals = proxy.receive_signal("ConfigChanged").unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for signal in signals {
            let text: String = signal.body().deserialize().unwrap();
            if sender.send(serde_json::from_str(&text).unwrap()).is_err() {
                return;
            }
        }
    });
    receiver
}

fn external_edits_are_announced_once(
    bus: &zbus::blocking::Connection,
    dir: &Path,
    announced: &Receiver<Config>,
) {
    let next = || announced.recv_timeout(Duration::from_secs(5));
    assert_eq!(
        next().unwrap().protected,
        ["perch-guarded"],
        "SetConfig announces"
    );
    // Longer than a refresh: our own write must not be taken for someone else's.
    assert!(announced.recv_timeout(Duration::from_secs(3)).is_err());

    let path = dir.join("config/perch/config.toml");
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("compact = false", "compact = true");
    std::fs::write(&path, text).unwrap();
    assert!(next().unwrap().compact, "an edit on disk announces");
    let seen: Config = serde_json::from_str(&call(bus, "GetConfig", &())).unwrap();
    assert!(seen.compact);
}

fn stop(bus: &zbus::blocking::Connection, ids: &[ProcId]) -> Vec<StopOutcome> {
    let reply = call(bus, "Stop", &serde_json::to_string(ids).unwrap());
    let results: Vec<StopResult> = serde_json::from_str(&reply).unwrap();
    assert_eq!(results.iter().map(|r| r.id).collect::<Vec<_>>(), ids);
    results.into_iter().map(|r| r.outcome).collect()
}

/// The only child of `parent`, once it exists.
fn child_of(parent: u32) -> u32 {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let path = format!("/proc/{parent}/task/{parent}/children");
        if let Some(pid) = std::fs::read_to_string(path)
            .unwrap()
            .split_whitespace()
            .next()
        {
            return pid.parse().unwrap();
        }
        assert!(Instant::now() < end, "no child appeared");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn stops_only_what_it_may(bus: &zbus::blocking::Connection, dir: &Path) {
    let guarded_shell = dir.join("perch-guarded");
    std::fs::copy("/bin/sh", &guarded_shell).unwrap();
    let mut polite = Owned::spawn("sleep", &["60"]);
    // An ignored signal stays ignored across exec.
    let mut stubborn = Owned::spawn("sh", &["-c", "trap '' TERM; exec sleep 60"]);
    let mut guarded = Owned::spawn(&guarded_shell, &["-c", "sleep 60; true"]);
    let guarded_child = id_of(child_of(guarded.0.id()));
    let end = Instant::now() + Duration::from_secs(5);
    while std::fs::read_to_string(format!("/proc/{}/comm", stubborn.0.id()))
        .unwrap()
        .trim()
        != "sleep"
    {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(20));
    }

    let apps: AppList = serde_json::from_str(&call(bus, "GetApps", &())).unwrap();
    let listed = |id: ProcId| {
        apps.apps
            .iter()
            .any(|a| a.processes.iter().any(|p| p.id == id))
    };
    assert!(listed(polite.id()) && listed(guarded_child));

    let wrong_start = ProcId {
        start: polite.id().start + 1,
        ..polite.id()
    };
    assert_eq!(stop(bus, &[wrong_start]), [StopOutcome::AlreadyGone]);
    assert_eq!(
        stop(bus, &[guarded.id(), guarded_child]),
        [StopOutcome::Protected, StopOutcome::Protected]
    );
    assert!(polite.alive() && guarded.alive());

    let stubborn_id = stubborn.id();
    let asked = Instant::now();
    let outcomes = stop(bus, &[polite.id(), stubborn_id]);
    let log = || std::fs::read_to_string(dir.join("state/perch/actions.log")).unwrap_or_default();
    assert_eq!(
        outcomes,
        [StopOutcome::Signalled, StopOutcome::Signalled],
        "{}",
        log()
    );
    assert!(
        asked.elapsed() < Duration::from_secs(2),
        "Stop must not wait for SIGKILL"
    );
    assert_eq!(
        polite.signal_that_ended_it(Duration::from_secs(2)),
        Some(libc::SIGTERM)
    );
    assert_eq!(
        stubborn.signal_that_ended_it(Duration::from_secs(6)),
        Some(libc::SIGKILL)
    );
    assert!(asked.elapsed() >= Duration::from_secs(3));
    assert_eq!(stop(bus, &[stubborn_id]), [StopOutcome::AlreadyGone]);

    let log = std::fs::read_to_string(dir.join("state/perch/actions.log")).unwrap();
    assert_eq!(log.matches("Signalled").count(), 2, "{log}");
    assert_eq!(log.matches("Protected").count(), 2, "{log}");
    // The guarded child is left to the guarded shell; end it with our own handle on its parent.
    kill_own_group(guarded.0.id());
}

/// Ends the process group this test made for one of its own children.
fn kill_own_group(leader: u32) {
    // SAFETY: a plain signal to a group whose leader is our unreaped child.
    unsafe {
        libc::kill(-(leader as libc::pid_t), libc::SIGKILL);
    }
}
