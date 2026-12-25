//! `GetHardware`: what the Details pages and the dashboard show. Asked for only while the
//! window is open. Anything the machine does not report is `None` or an empty list, and the
//! window then leaves that line out.
use crate::ProcId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hardware {
    pub system: SystemInfo,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub gpus: Vec<Gpu>,
    pub drives: Vec<Drive>,
    pub filesystems: Vec<Filesystem>,
    pub links: Vec<Link>,
    /// Laptop batteries only, not those of mice or headsets.
    pub batteries: Vec<Battery>,
    pub sensors: Vec<Sensor>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemInfo {
    pub hostname: String,
    /// Maker and model, such as `Dell Latitude 5440`.
    pub model: Option<String>,
    pub os: String,
    pub kernel: String,
    pub uptime: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub model: Option<String>,
    pub architecture: String,
    pub sockets: Option<u32>,
    /// Physical cores.
    pub cores: Option<u32>,
    /// Logical CPUs.
    pub threads: u32,
    /// Percent busy per logical CPU since the previous call.
    pub per_thread: Vec<f64>,
    /// Average across the logical CPUs now.
    pub mhz: Option<f64>,
    pub max_mhz: Option<f64>,
    pub temp_c: Option<f64>,
    pub l3_cache: Option<u64>,
    /// `VT-x` or `AMD-V`.
    pub virtualization: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub slots_used: Option<u32>,
    pub slots_total: Option<u32>,
    /// The speed it runs at, in MT/s.
    pub speed_mts: Option<u32>,
    pub form_factor: Option<String>,
    /// `DDR5`.
    pub kind: Option<String>,
    pub type_detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Gpu {
    pub name: String,
    pub driver: Option<String>,
    pub busy_pct: Option<f64>,
    /// `busy_pct` was added up from the user's own processes, as the driver has no total.
    pub own_only: bool,
    pub mhz: Option<f64>,
    pub max_mhz: Option<f64>,
    pub mem_used: Option<u64>,
    /// `None` for graphics that share the main memory.
    pub mem_total: Option<u64>,
    pub temp_c: Option<f64>,
    pub watts: Option<f64>,
    pub engines: Vec<GpuEngine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuEngine {
    pub kind: EngineKind,
    pub busy_pct: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    /// 3D and drawing.
    Render,
    /// Decoding and encoding video.
    Video,
    Copy,
    Compute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriveKind {
    Nvme,
    Ssd,
    Hdd,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drive {
    /// `nvme0n1`.
    pub name: String,
    pub model: Option<String>,
    pub kind: DriveKind,
    pub size: u64,
    pub removable: bool,
    /// Bytes per second since the previous call.
    pub read: f64,
    pub write: f64,
    pub read_total: u64,
    pub write_total: u64,
    /// Percent of the time it was busy.
    pub busy_pct: f64,
    pub temp_c: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filesystem {
    pub mount: String,
    /// `ext4`.
    pub kind: String,
    pub total: u64,
    pub used: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Wifi,
    Ethernet,
    /// Tunnels, whose traffic is also counted on the link beneath them.
    Vpn,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// `wlp44s0`.
    pub name: String,
    pub kind: LinkKind,
    pub up: bool,
    pub down_rate: f64,
    pub up_rate: f64,
    pub down_total: u64,
    pub up_total: u64,
    pub speed_mbps: Option<u32>,
    pub addresses: Vec<String>,
    pub mac: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatteryState {
    Charging,
    Discharging,
    Full,
    /// Plugged in and holding, often because of a charge limit.
    NotCharging,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    pub name: String,
    pub state: BatteryState,
    pub charge_pct: f64,
    /// What a full charge holds now, as a percentage of when it was new.
    pub health_pct: Option<f64>,
    pub cycles: Option<u32>,
    /// Going in or out, always positive.
    pub watts: Option<f64>,
    /// Until empty, or until full while charging.
    pub seconds_left: Option<u64>,
    pub full_wh: Option<f64>,
    pub design_wh: Option<f64>,
    pub volts: Option<f64>,
    pub technology: Option<String>,
    pub maker: Option<String>,
    pub model: Option<String>,
    pub temp_c: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SensorKind {
    /// Degrees Celsius.
    Temperature,
    /// Turns per minute.
    Fan,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sensor {
    pub label: String,
    pub kind: SensorKind,
    pub value: f64,
    /// Where the part slows down or shuts off, when it says.
    pub limit: Option<f64>,
}

/// One line of JSON from `perch-admin`, the root helper the window starts through polkit.
/// The helper writes one for every line it reads and exits when its input closes. It only
/// ever reads the system.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AdminReading {
    /// The processor package, averaged since the previous reading.
    pub cpu_watts: Option<f64>,
    pub drives: Vec<DriveHealth>,
    /// Processes of other users: the numbers `perchd` may not read.
    pub processes: Vec<AdminProcess>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveHealth {
    /// Matches `Drive::name`.
    pub name: String,
    /// The drive's own verdict.
    pub healthy: Option<bool>,
    /// Rated life used up, which can pass 100.
    pub worn_pct: Option<u32>,
    pub power_on_hours: Option<u64>,
    /// Bytes written over its whole life.
    pub written: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub media_errors: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminProcess {
    pub id: ProcId,
    pub rss: u64,
    pub swap: u64,
    pub io: crate::ProcIo,
    pub net: crate::ProcNet,
}
