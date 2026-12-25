//! What a page is drawn from, borrowed from the window for one drawing.
use crate::format::Units;
use crate::model::HardwareState;
use crate::stop::Button;
use perch_proto::{AdminReading, AppList, Config, History, ProcId, Totals};
use std::collections::HashSet;

pub struct Snapshot<'a> {
    pub totals: &'a Totals,
    pub apps: &'a AppList,
    pub hardware: &'a HardwareState,
    /// What `perch-admin` read, once unlocked.
    pub admin: Option<&'a AdminReading>,
    /// The range on screen, once it has arrived.
    pub history: Option<&'a History>,
    /// The daemon is too old to record history.
    pub unrecorded: bool,
    pub config: &'a Config,
    pub units: Units,
    /// The Stop button waiting to be confirmed.
    pub armed: Option<Button>,
    pub stopping: HashSet<ProcId>,
    pub home: &'a str,
    /// The Overview is being rearranged.
    pub editing: bool,
    /// Apps' graphs on a resource page are one stack rather than one each.
    pub stacked: bool,
}

impl Snapshot<'_> {
    /// Said where a graph has nothing to draw.
    pub fn no_history(&self) -> &'static str {
        if self.unrecorded {
            "Restart Perch’s service to record history"
        } else {
            "Nothing recorded yet"
        }
    }
}
