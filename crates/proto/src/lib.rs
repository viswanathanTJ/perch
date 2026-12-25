//! The contract between `perchd`, the `perch` window and the GNOME extension.
//!
//! Every D-Bus method and signal carries one JSON string holding a type from this crate,
//! so JavaScript reads it with `JSON.parse`. Sizes are bytes, rates are bytes per second,
//! percentages are 0..=100, and durations are seconds unless the name says otherwise.

mod config;
pub mod fixtures;
mod hardware;
mod history;

pub use config::*;
pub use hardware::*;
pub use history::*;
use serde::{Deserialize, Serialize};

pub const BUS_NAME: &str = "org.perch.Monitor1";
pub const OBJECT_PATH: &str = "/org/perch/Monitor1";
pub const APP_ID: &str = "org.perch.Perch";

/// Always-on numbers for the top bar. Sent with the `Totals` signal at every refresh.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    pub cpu: CpuTotals,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_cached: u64,
    /// Memory pressure (PSI `some avg10`), when the kernel exposes it.
    pub mem_pressure: Option<f64>,
    pub swap_total: u64,
    pub swap_used: u64,
    pub disk_total: u64,
    pub disk_used: u64,
    pub disk_read: f64,
    pub disk_write: f64,
    /// Bytes since boot, on the physical disks.
    pub disk_read_total: u64,
    pub disk_write_total: u64,
    pub net_down: f64,
    pub net_up: f64,
    pub net_down_total: u64,
    pub net_up_total: u64,
    pub health: Health,
    /// The processor, in degrees Celsius.
    pub temp_c: Option<f64>,
    pub battery: Option<BatteryLevel>,
    /// Set while Perch keeps the computer awake.
    pub awake: Option<Awake>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BatteryLevel {
    pub charge_pct: f64,
    pub charging: bool,
    /// Going in or out, always positive.
    pub watts: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Awake {
    /// Unix seconds, or `None` until it is turned off.
    pub until: Option<u64>,
    /// The screen stays on too.
    pub screen: bool,
}

/// What `SetAwake` takes. `null` lets the computer sleep again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakeRequest {
    /// `None` until it is turned off.
    pub minutes: Option<u32>,
    pub screen: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuTotals {
    pub used: f64,
    pub user: f64,
    pub system: f64,
    pub cores: u32,
    pub load: [f64; 3],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HealthGrade {
    /// No probe has finished yet.
    #[default]
    Unknown,
    Good,
    Fair,
    Poor,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Health {
    pub grade: HealthGrade,
    pub latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_pct: Option<f64>,
    pub dns_ms: Option<f64>,
    pub route: Option<Route>,
    pub wifi: Option<Wifi>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub interface: String,
    pub vpn: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wifi {
    pub ssid: String,
    /// Signal strength, 0..=100.
    pub signal_pct: u8,
}

/// Names one process for its whole life: `"<pid>:<start time in ticks>"`.
/// A reused PID has another start time, so it can never be stopped by mistake.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub struct ProcId {
    pub pid: u32,
    pub start: u64,
}

impl From<ProcId> for String {
    fn from(id: ProcId) -> String {
        format!("{}:{}", id.pid, id.start)
    }
}

impl TryFrom<String> for ProcId {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let parsed = s.split_once(':').and_then(|(pid, start)| {
            Some(ProcId {
                pid: pid.parse().ok()?,
                start: start.parse().ok()?,
            })
        });
        parsed.ok_or_else(|| format!("bad process id {s:?}"))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Process {
    pub id: ProcId,
    pub ppid: u32,
    pub name: String,
    pub command: String,
    pub cwd: Option<String>,
    pub user: String,
    pub age: u64,
    /// Percent of the whole machine, so all processes add up to at most 100.
    pub cpu: f64,
    pub cpu_time: u64,
    pub threads: u32,
    /// Voluntary context switches per second.
    pub wakeups: f64,
    /// RAM in use. Memory shared between processes is split among them, so apps add up.
    /// For other users' processes the kernel only gives the unsplit figure.
    pub rss: u64,
    pub swap: u64,
    /// `None` when the kernel does not let us read it (other users' processes).
    pub io: Option<ProcIo>,
    pub net: Option<ProcNet>,
    /// Percent of the GPU, when the driver says.
    pub gpu: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcIo {
    pub read_total: u64,
    pub write_total: u64,
    pub read: f64,
    pub write: f64,
}

/// TCP only. `*_total` counts since Perch began watching.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcNet {
    pub down_total: u64,
    pub up_total: u64,
    pub down: f64,
    pub up: f64,
}

/// An app: a root process and everything it started. `processes[0]` is the root.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    /// Why Stop is refused, or `None` when the app can be stopped.
    pub protected: Option<String>,
    pub processes: Vec<Process>,
    /// Seconds since it last did anything, as far as Perch has watched. `None` while it
    /// is in use, or when Perch cannot tell yet.
    pub idle_for: Option<u64>,
    /// Set when it looks left behind. Shown as Unused.
    pub unused: Option<IdleReason>,
    /// TCP ports it listens on, lowest first.
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppList {
    pub apps: Vec<App>,
}

/// What a hover panel lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TopBy {
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopApp {
    pub name: String,
    pub protected: Option<String>,
    /// Percent of the whole machine.
    pub cpu: f64,
    /// RAM and swap.
    pub memory: u64,
    pub gpu: f64,
    /// Reading and writing, bytes per second.
    pub disk: f64,
    pub down: f64,
    pub up: f64,
    /// Every process of the app, for `Stop`. The root comes first.
    pub ids: Vec<ProcId>,
}

/// The biggest apps, largest first. Apps using none of it are left out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TopApps {
    pub apps: Vec<TopApp>,
}

impl TopApps {
    pub fn of(list: &AppList, by: TopBy, rows: usize) -> TopApps {
        let rate = |a: &App, of: fn(&Process) -> Option<f64>| -> f64 {
            a.processes.iter().filter_map(of).sum()
        };
        let amount = |a: &TopApp| match by {
            TopBy::Cpu => a.cpu,
            TopBy::Memory => a.memory as f64,
            TopBy::Gpu => a.gpu,
            TopBy::Disk => a.disk,
            TopBy::Network => a.down + a.up,
        };
        let mut apps: Vec<TopApp> = list
            .apps
            .iter()
            .map(|a| TopApp {
                name: a.name.clone(),
                protected: a.protected.clone(),
                cpu: a.processes.iter().map(|p| p.cpu).sum(),
                memory: a.processes.iter().map(|p| p.rss + p.swap).sum(),
                gpu: a.processes.iter().filter_map(|p| p.gpu).sum(),
                disk: rate(a, |p| p.io.map(|io| io.read + io.write)),
                down: rate(a, |p| p.net.map(|net| net.down)),
                up: rate(a, |p| p.net.map(|net| net.up)),
                ids: a.processes.iter().map(|p| p.id).collect(),
            })
            .filter(|a| amount(a) > 0.0)
            .collect();
        apps.sort_by(|a, b| amount(b).total_cmp(&amount(a)));
        apps.truncate(rows);
        TopApps { apps }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetApp {
    pub name: String,
    pub down: f64,
    pub up: f64,
}

/// Apps with traffic right now, busiest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NetApps {
    pub apps: Vec<NetApp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdleReason {
    TerminalClosed,
    NoWindow,
    BackgroundSession,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdleApp {
    pub reason: IdleReason,
    /// How long it has been quiet, as far as Perch has watched.
    pub idle_for: u64,
    pub app: App,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IdleList {
    pub apps: Vec<IdleApp>,
    /// False until the CPU history is long enough to judge.
    pub ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StopOutcome {
    /// SIGTERM sent; SIGKILL follows after 4 s if it is still alive.
    Signalled,
    AlreadyGone,
    Protected,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StopResult {
    pub id: ProcId,
    pub outcome: StopOutcome,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_apps_sum_their_processes_and_sort() {
        let list = fixtures::apps();
        let top = TopApps::of(&list, TopBy::Memory, 2);
        let names: Vec<_> = top.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Firefox", "VS Code"]);
        assert_eq!(top.apps[0].ids.len(), 3);
        let by_cpu = TopApps::of(&list, TopBy::Cpu, 20);
        assert_eq!(by_cpu.apps[1].name, "GNOME Shell");
        assert_eq!(by_cpu.apps.len(), 3, "idle apps are left out");
        assert!(TopApps::of(&list, TopBy::Gpu, 20).apps.len() < 3);
    }

    #[test]
    fn proc_id_round_trips_as_a_string() {
        let id = ProcId {
            pid: 42,
            start: 9001,
        };
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"42:9001\"");
        assert_eq!(serde_json::from_str::<ProcId>("\"42:9001\"").unwrap(), id);
        for bad in ["\"42\"", "\"-1:3\"", "\"a:b\"", "\"\""] {
            assert!(serde_json::from_str::<ProcId>(bad).is_err(), "{bad}");
        }
    }
}
