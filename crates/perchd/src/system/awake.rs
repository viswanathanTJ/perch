//! Keeping the computer awake: logind is asked to block sleep, and GNOME to keep the
//! screen on. Both last only as long as `perchd` holds what it was given, so they end
//! with it however it ends.

use perch_proto::{Awake, AwakeRequest};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zbus::blocking::{connection::Builder, Connection};
use zbus::zvariant::OwnedFd;

const WHO: &str = "Perch";
const WHY: &str = "Kept awake from Perch";
/// GNOME's flag for not marking the session idle, which would blank the screen.
const IDLE: u32 = 8;
const SESSION_MANAGER: &str = "org.gnome.SessionManager";
const SESSION_MANAGER_PATH: &str = "/org/gnome/SessionManager";
/// How late after its deadline a hold may end.
const TICK: Duration = Duration::from_secs(2);

type Connect = Box<dyn Fn() -> zbus::Result<Connection> + Send + Sync>;

struct Held {
    awake: Awake,
    /// logind blocks sleep until this is closed.
    _sleep: OwnedFd,
    /// The connection GNOME's inhibitor belongs to, and its number.
    screen: Option<(Connection, u32)>,
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some((bus, cookie)) = &self.screen {
            let manager = Some(SESSION_MANAGER);
            let _ = bus.call_method(
                manager,
                SESSION_MANAGER_PATH,
                manager,
                "Uninhibit",
                &(*cookie,),
            );
        }
    }
}

#[derive(Default)]
struct State {
    held: Option<Held>,
    /// Counts the requests, so a deadline ends only the hold it was set for.
    request: u64,
}

pub struct Keeper {
    system: Connect,
    session: Connect,
    state: Arc<Mutex<State>>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the other side said, without zbus's wrapping.
fn reason(error: zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, message, _) => message.unwrap_or_else(|| name.to_string()),
        other => other.to_string(),
    }
}

impl Default for Keeper {
    fn default() -> Self {
        let timeout = Duration::from_secs(5);
        Keeper::new(
            Box::new(move || Builder::system()?.method_timeout(timeout).build()),
            Box::new(move || Builder::session()?.method_timeout(timeout).build()),
        )
    }
}

impl Keeper {
    fn new(system: Connect, session: Connect) -> Keeper {
        Keeper {
            system,
            session,
            state: Arc::default(),
        }
    }

    pub fn status(&self) -> Option<Awake> {
        let mut state = self.state.lock().unwrap();
        let over = |h: &Held| h.awake.until.is_some_and(|until| unix_now() >= until);
        if state.held.as_ref().is_some_and(over) {
            state.held = None;
        }
        state.held.as_ref().map(|h| h.awake)
    }

    /// `None` lets the computer sleep again. A request that cannot be met in full
    /// leaves things as they were.
    pub fn set(&self, request: Option<AwakeRequest>) -> Result<(), String> {
        let held = request.map(|r| self.hold(r)).transpose()?;
        let until = held.as_ref().and_then(|h| h.awake.until);
        let mut state = self.state.lock().unwrap();
        state.request += 1;
        // The one before is let go only now that the new one is in place.
        state.held = held;
        if let Some(until) = until {
            end_at(self.state.clone(), state.request, until)?;
        }
        Ok(())
    }

    fn hold(&self, request: AwakeRequest) -> Result<Held, String> {
        let sleep = self.block_sleep().map_err(|e| {
            format!(
                "The system did not let Perch block sleep: {e}. An administrator may have to \
                 allow it (polkit action org.freedesktop.login1.inhibit-block-sleep)."
            )
        })?;
        let screen = request.screen.then(|| self.keep_screen_on()).transpose();
        let screen = screen.map_err(|e| {
            format!(
                "The screen cannot be kept on, as GNOME's session manager did not agree: {e}. \
                 Leave \"keep the screen on\" off to only stop the computer sleeping."
            )
        })?;
        let until = request
            .minutes
            .map(|m| unix_now().saturating_add(u64::from(m) * 60));
        Ok(Held {
            awake: Awake {
                until,
                screen: request.screen,
            },
            _sleep: sleep,
            screen,
        })
    }

    fn block_sleep(&self) -> Result<OwnedFd, String> {
        let bus = (self.system)().map_err(reason)?;
        let reply = bus
            .call_method(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1",
                Some("org.freedesktop.login1.Manager"),
                "Inhibit",
                &("sleep:idle", WHO, WHY, "block"),
            )
            .map_err(reason)?;
        reply.body().deserialize().map_err(reason)
    }

    fn keep_screen_on(&self) -> Result<(Connection, u32), String> {
        let bus = (self.session)().map_err(reason)?;
        let manager = Some(SESSION_MANAGER);
        let cookie = bus
            .call_method(
                manager,
                SESSION_MANAGER_PATH,
                manager,
                "Inhibit",
                // The app, no window, why, and what to hold back.
                &("org.perch.Perch", 0u32, WHY, IDLE),
            )
            .map_err(reason)?
            .body()
            .deserialize()
            .map_err(reason)?;
        Ok((bus, cookie))
    }
}

/// Lets go at `until`, in Unix seconds. By the wall clock, so time asleep counts.
fn end_at(state: Arc<Mutex<State>>, request: u64, until: u64) -> Result<(), String> {
    let wait = move || loop {
        std::thread::sleep(TICK.min(Duration::from_secs(until.saturating_sub(unix_now()))));
        let mut state = state.lock().unwrap();
        if state.request != request {
            return;
        }
        if unix_now() >= until {
            state.held = None;
            return;
        }
    };
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(wait)
        .map(drop)
        .map_err(|e| format!("cannot set the deadline: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::os::unix::net::UnixStream;
    use std::process::{Child, Command, Stdio};
    use zbus::{fdo, interface};

    /// Stands in for logind: each `Inhibit` hands out one end of a pipe.
    #[derive(Default, Clone)]
    struct Login {
        held: Arc<Mutex<Vec<UnixStream>>>,
        refuse: bool,
    }

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Login {
        fn inhibit(&self, what: &str, _who: &str, _why: &str, mode: &str) -> fdo::Result<OwnedFd> {
            assert_eq!((what, mode), ("sleep:idle", "block"));
            if self.refuse {
                return Err(fdo::Error::AccessDenied("Permission denied".into()));
            }
            let (ours, theirs) = UnixStream::pair().unwrap();
            ours.set_nonblocking(true).unwrap();
            self.held.lock().unwrap().push(ours);
            Ok(std::os::fd::OwnedFd::from(theirs).into())
        }
    }

    impl Login {
        /// Which of the holds handed out are still held.
        fn held(&self) -> Vec<bool> {
            let still = |mut s: &UnixStream| match s.read(&mut [0]) {
                Ok(read) => read > 0,
                Err(e) => e.kind() == std::io::ErrorKind::WouldBlock,
            };
            self.held.lock().unwrap().iter().map(still).collect()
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

    #[derive(Default, Clone)]
    struct Session {
        /// Cookies handed out and not yet returned.
        held: Arc<Mutex<Vec<u32>>>,
        next: Arc<Mutex<u32>>,
    }

    #[interface(name = "org.gnome.SessionManager")]
    impl Session {
        fn inhibit(&self, _app: &str, _window: u32, _why: &str, flags: u32) -> u32 {
            assert_eq!(flags, IDLE);
            let mut next = self.next.lock().unwrap();
            *next += 1;
            self.held.lock().unwrap().push(*next);
            *next
        }

        fn uninhibit(&self, cookie: u32) {
            self.held.lock().unwrap().retain(|&c| c != cookie);
        }
    }

    /// A bus of its own, so nothing here can reach the real logind or GNOME.
    struct Bus {
        daemon: Child,
        address: String,
    }

    impl Bus {
        fn new() -> Bus {
            let mut daemon = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("dbus-daemon");
            let mut address = String::new();
            let mut out = BufReader::new(daemon.stdout.take().unwrap());
            out.read_line(&mut address).unwrap();
            let address = address.trim().to_owned();
            Bus { daemon, address }
        }

        fn connection(&self) -> Builder<'_> {
            Builder::address(self.address.as_str()).unwrap()
        }

        /// The way to `object`, which answers to `name` on this bus alone.
        fn serve<I>(&self, name: &str, path: &'static str, object: I) -> Connect
        where
            I: zbus::object_server::Interface,
        {
            let server = self.connection().serve_at(path, object).unwrap();
            let server = server.name(name.to_owned()).unwrap().build().unwrap();
            let address = self.address.clone();
            Box::new(move || {
                let _alive = &server;
                Builder::address(address.as_str())?.build()
            })
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    const LOGIN: &str = "org.freedesktop.login1";
    const LOGIN_PATH: &str = "/org/freedesktop/login1";

    fn keeper(bus: &Bus, login: &Login, session: &Session) -> Keeper {
        Keeper::new(
            bus.serve(LOGIN, LOGIN_PATH, login.clone()),
            bus.serve(SESSION_MANAGER, SESSION_MANAGER_PATH, session.clone()),
        )
    }

    fn request(minutes: Option<u32>, screen: bool) -> Option<AwakeRequest> {
        Some(AwakeRequest { minutes, screen })
    }

    #[test]
    fn a_hold_lasts_until_it_is_let_go() {
        let (bus, login, session) = (Bus::new(), Login::default(), Session::default());
        let keeper = keeper(&bus, &login, &session);
        assert_eq!(keeper.status(), None);
        keeper.set(request(None, false)).unwrap();
        login.assert_held(&[true]);
        assert!(session.held.lock().unwrap().is_empty());
        let awake = keeper.status().unwrap();
        assert_eq!((awake.until, awake.screen), (None, false));
        keeper.set(None).unwrap();
        login.assert_held(&[false]);
        assert_eq!(keeper.status(), None);
    }

    #[test]
    fn a_new_request_replaces_the_old_one() {
        let (bus, login, session) = (Bus::new(), Login::default(), Session::default());
        let keeper = keeper(&bus, &login, &session);
        keeper.set(request(Some(30), true)).unwrap();
        assert_eq!(*session.held.lock().unwrap(), [1]);
        let until = keeper.status().unwrap().until.unwrap();
        assert!((1795..=1800).contains(&(until - unix_now())));

        keeper.set(request(None, true)).unwrap();
        login.assert_held(&[false, true]);
        assert_eq!(*session.held.lock().unwrap(), [2]);
        keeper.set(request(None, false)).unwrap();
        login.assert_held(&[false, false, true]);
        assert!(session.held.lock().unwrap().is_empty());
    }

    #[test]
    fn a_hold_ends_by_itself_at_its_deadline() {
        let (bus, login, session) = (Bus::new(), Login::default(), Session::default());
        let keeper = keeper(&bus, &login, &session);
        keeper.set(request(Some(0), true)).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        login.assert_held(&[false]);
        assert!(session.held.lock().unwrap().is_empty());
        assert_eq!(keeper.status(), None);
    }

    #[test]
    fn a_refusal_says_what_to_do_and_keeps_the_hold_before() {
        let (bus, login, session) = (Bus::new(), Login::default(), Session::default());
        let first = keeper(&bus, &login, &session);
        first.set(request(None, false)).unwrap();
        let other = Bus::new();
        let refusing = Login {
            refuse: true,
            ..Login::default()
        };
        let keeper = Keeper {
            system: other.serve(LOGIN, LOGIN_PATH, refusing),
            ..first
        };
        let error = keeper.set(request(None, false)).unwrap_err();
        assert!(
            error.contains("Permission denied") && error.contains("inhibit-block-sleep"),
            "{error}"
        );
        login.assert_held(&[true]);
        assert!(keeper.status().is_some());
    }

    #[test]
    fn a_screen_that_cannot_be_kept_on_leaves_nothing_held() {
        let (bus, login) = (Bus::new(), Login::default());
        let keeper = Keeper::new(
            bus.serve(LOGIN, LOGIN_PATH, login.clone()),
            Box::new(|| Err(zbus::Error::Failure("no session bus".into()))),
        );
        let error = keeper.set(request(None, true)).unwrap_err();
        assert!(error.contains("screen"), "{error}");
        login.assert_held(&[false]);
        assert_eq!(keeper.status(), None);
    }
}
