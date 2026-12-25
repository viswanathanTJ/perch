use perch_proto::*;

/// What the D-Bus service needs. `mock` answers from fixtures; `system` reads the machine.
///
/// Methods take `&self` so that a slow scan never holds up the refresh.
pub trait Backend: Send + Sync {
    /// Called once, after this process owns the bus name.
    fn start(&self) {}
    /// Takes a new sample. Called once per refresh.
    fn totals(&self) -> Totals;
    fn apps(&self) -> AppList;
    fn net_apps(&self) -> NetApps;
    fn hardware(&self) -> Hardware;
    /// A `History`, already written out.
    fn history(&self, range: Range) -> serde_json::Result<String>;
    fn idle(&self) -> IdleList;
    fn stop(&self, ids: &[ProcId]) -> Vec<StopResult>;
    fn config(&self) -> Config;
    fn set_config(&self, config: Config) -> Result<(), String>;
    /// `None` lets the computer sleep again. Ends by itself after the time asked for.
    fn set_awake(&self, request: Option<AwakeRequest>) -> Result<(), String>;
    /// PIDs that own a window, from the GNOME extension.
    fn set_windows(&self, pids: Vec<u32>);
}
