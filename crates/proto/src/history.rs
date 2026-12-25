//! `GetHistory`: what every graph in the window draws. `perchd` records it all the time, so
//! the graphs are full when the window opens.
use crate::ProcId;
use serde::{Deserialize, Serialize};

/// Points in every series, oldest first.
pub const HISTORY_POINTS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Range {
    FiveMinutes,
    Hour,
    TwelveHours,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::FiveMinutes, Range::Hour, Range::TwelveHours];

    pub fn seconds(self) -> u64 {
        match self {
            Range::FiveMinutes => 300,
            Range::Hour => 3600,
            Range::TwelveHours => 12 * 3600,
        }
    }
}

/// `HISTORY_POINTS` averages, the last one ending now. `None` where nothing was recorded:
/// before Perch or the app started, or while the computer slept.
pub type Series = Vec<Option<f32>>;

/// Units are those of `Totals`: percent, bytes, and bytes per second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub range: Range,
    /// Unix milliseconds of the last point.
    pub end_ms: u64,
    pub cpu: Series,
    /// One per logical CPU.
    pub threads: Vec<Series>,
    pub mem_used: Series,
    pub mem_cached: Series,
    pub gpu: Series,
    pub disk_read: Series,
    pub disk_write: Series,
    pub net_down: Series,
    pub net_up: Series,
    pub battery_watts: Series,
    /// Labelled as in `Hardware::sensors`.
    pub temperatures: Vec<SensorHistory>,
    /// Every running app, and any that ended but was among the biggest in this range.
    /// While nobody asks for apps they are sampled only once a minute.
    pub apps: Vec<AppHistory>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensorHistory {
    pub label: String,
    pub values: Series,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppHistory {
    /// The root process, as in `App::processes[0]`.
    pub id: ProcId,
    pub name: String,
    pub cpu: Series,
    /// RAM and swap.
    pub memory: Series,
    pub gpu: Series,
    /// Reading and writing.
    pub disk: Series,
    /// Down and up.
    pub network: Series,
}
