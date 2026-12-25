//! Internet health, measured on its own thread: nothing here may hold up the refresh.

use super::netlink;
use perch_proto::{Health, HealthGrade, Limit, ProbeConfig, Wifi};
use std::collections::VecDeque;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const WINDOW: usize = 20;
/// Latency is averaged over this many of the newest answers.
const RECENT: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const LOSS_IS_POOR: f64 = 10.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub probe: ProbeConfig,
    pub latency_ms: Limit,
}

#[derive(Debug, Default, PartialEq)]
struct Summary {
    grade: HealthGrade,
    latency_ms: Option<f64>,
    jitter_ms: Option<f64>,
    loss_pct: Option<f64>,
}

/// Grades the probes, oldest first; `None` is a probe that got no answer.
fn summarize(window: &VecDeque<Option<f64>>, limit: Limit) -> Summary {
    if window.is_empty() {
        return Summary::default();
    }
    let answers: Vec<f64> = window.iter().flatten().copied().collect();
    let mean = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
    let latency_ms = mean(&answers[answers.len().saturating_sub(RECENT)..]);
    let steps: Vec<f64> = answers.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    let loss = (window.len() - answers.len()) as f64 * 100.0 / window.len() as f64;
    let grade = match latency_ms {
        None => HealthGrade::Poor,
        Some(ms) if ms >= limit.red || loss >= LOSS_IS_POOR => HealthGrade::Poor,
        Some(ms) if ms >= limit.amber || loss > 0.0 => HealthGrade::Fair,
        Some(_) => HealthGrade::Good,
    };
    Summary {
        grade,
        latency_ms,
        jitter_ms: mean(&steps),
        loss_pct: Some(loss),
    }
}

fn millis(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// How long a TCP handshake takes. The name is resolved first, outside the timing.
fn connect_time(target: &str) -> Option<f64> {
    target.to_socket_addrs().ok()?.take(2).find_map(|address| {
        let start = Instant::now();
        TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).ok()?;
        Some(millis(start))
    })
}

fn dns_time(name: &str) -> Option<f64> {
    let start = Instant::now();
    (name, 443).to_socket_addrs().ok()?.next()?;
    Some(millis(start))
}

pub(super) const NM: &str = "org.freedesktop.NetworkManager";

/// A plain `Properties.Get`: a cached proxy would subscribe to every change.
pub(super) fn property<T: TryFrom<OwnedValue>>(
    bus: &zbus::blocking::Connection,
    path: &str,
    interface: &str,
    name: &str,
) -> Option<T> {
    let reply = bus
        .call_method(
            Some(NM),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(interface, name),
        )
        .ok()?;
    let value: OwnedValue = reply.body().deserialize().ok()?;
    T::try_from(value).ok()
}

fn wifi(bus: &zbus::blocking::Connection) -> Option<Wifi> {
    const WIFI_DEVICE: u32 = 2;
    let devices: Vec<OwnedObjectPath> =
        property(bus, "/org/freedesktop/NetworkManager", NM, "Devices")?;
    devices.iter().find_map(|device| {
        let kind: u32 = property(
            bus,
            device.as_str(),
            "org.freedesktop.NetworkManager.Device",
            "DeviceType",
        )?;
        (kind == WIFI_DEVICE).then_some(())?;
        let interface = "org.freedesktop.NetworkManager.Device.Wireless";
        let point: OwnedObjectPath =
            property(bus, device.as_str(), interface, "ActiveAccessPoint")?;
        (point.as_str() != "/").then_some(())?;
        let interface = "org.freedesktop.NetworkManager.AccessPoint";
        let ssid: Vec<u8> = property(bus, point.as_str(), interface, "Ssid")?;
        let signal_pct: u8 = property(bus, point.as_str(), interface, "Strength")?;
        Some(Wifi {
            ssid: String::from_utf8_lossy(&ssid).into_owned(),
            signal_pct,
        })
    })
}

pub(super) fn system_bus() -> Option<zbus::blocking::Connection> {
    zbus::blocking::connection::Builder::system()
        .ok()?
        .method_timeout(Duration::from_secs(2))
        .build()
        .ok()
}

fn watch(mut settings: Settings, changes: Receiver<Settings>, latest: Arc<Mutex<Health>>) {
    let bus = system_bus();
    let mut window = VecDeque::with_capacity(WINDOW + 1);
    let mut dns_ms = None;
    loop {
        let route = netlink::default_route().map(|r| perch_proto::Route {
            interface: r.interface,
            vpn: r.vpn,
        });
        let wifi = bus.as_ref().and_then(wifi);
        let publish = |window: &VecDeque<Option<f64>>, dns_ms| {
            let s = summarize(window, settings.latency_ms);
            *latest.lock().unwrap() = Health {
                grade: s.grade,
                latency_ms: s.latency_ms,
                jitter_ms: s.jitter_ms,
                loss_pct: s.loss_pct,
                dns_ms,
                route: route.clone(),
                wifi: wifi.clone(),
            };
        };
        if settings.probe.enabled {
            window.push_back(connect_time(&settings.probe.target));
            if window.len() > WINDOW {
                window.pop_front();
            }
            // Published before the lookup, which can block for many seconds.
            publish(&window, dns_ms);
            dns_ms = dns_time(&settings.probe.dns_name);
        }
        publish(&window, dns_ms);

        match changes.recv_timeout(Duration::from_secs(settings.probe.interval_secs.into())) {
            Ok(new) => {
                if new.probe != settings.probe {
                    window.clear();
                    dns_ms = None;
                }
                settings = new;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Starts the thread. Send it new settings whenever they change.
pub fn spawn(settings: Settings, latest: Arc<Mutex<Health>>) -> Sender<Settings> {
    let (sender, changes) = std::sync::mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("health".into())
        .stack_size(256 * 1024);
    if let Err(e) = thread.spawn(move || watch(settings, changes, latest)) {
        eprintln!("perchd: cannot watch internet health: {e}");
    }
    sender
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Limit = Limit {
        amber: 80.0,
        red: 200.0,
    };

    fn of(probes: &[Option<f64>]) -> Summary {
        summarize(&probes.iter().copied().collect(), LIMIT)
    }

    #[test]
    fn grading() {
        assert_eq!(of(&[]), Summary::default());
        let good = of(&[Some(20.0), Some(30.0), Some(25.0)]);
        assert_eq!(
            (good.grade, good.latency_ms, good.jitter_ms, good.loss_pct),
            (HealthGrade::Good, Some(25.0), Some(7.5), Some(0.0))
        );
        assert_eq!(of(&[Some(90.0)]).grade, HealthGrade::Fair);
        assert_eq!(of(&[Some(250.0)]).grade, HealthGrade::Poor);
        assert_eq!(of(&[None, None]).grade, HealthGrade::Poor);
        let mut one_lost = vec![Some(20.0); 19];
        one_lost.push(None);
        assert_eq!(of(&one_lost).grade, HealthGrade::Fair);
        one_lost[0] = None;
        assert_eq!(of(&one_lost).grade, HealthGrade::Poor);
    }

    #[test]
    fn a_handshake_is_timed_and_a_closed_port_is_loss() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let target = listener.local_addr().unwrap().to_string();
        assert!(connect_time(&target).is_some());
        drop(listener);
        assert_eq!(connect_time(&target), None);
    }
}
