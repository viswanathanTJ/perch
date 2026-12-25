//! The Apps table: a row per app, how it is ordered and which are shown.
use perch_proto::{App, AppList, IdleReason, ProcId};
use std::cmp::Ordering;

/// An app counts as idle after this long without doing anything.
pub const IDLE_AFTER_SECS: u64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    InUse,
    Idle(u64),
    /// Left behind: its terminal closed, or it has no window.
    Unused(IdleReason),
    System,
}

impl Status {
    pub fn label(self) -> String {
        match self {
            Status::InUse => "In use".to_string(),
            Status::Idle(secs) => format!("Idle {}", age(secs)),
            Status::Unused(_) => "Unused".to_string(),
            Status::System => "System".to_string(),
        }
    }

    pub fn why(self) -> Option<&'static str> {
        match self {
            Status::Unused(IdleReason::TerminalClosed) => Some("Its terminal was closed"),
            Status::Unused(IdleReason::NoWindow) => Some("It has no window"),
            Status::Unused(IdleReason::BackgroundSession) => Some("A background session"),
            Status::InUse | Status::Idle(_) | Status::System => None,
        }
    }

    /// Unused first, then the longest idle.
    fn rank(self) -> (u8, u64) {
        match self {
            Status::System => (0, 0),
            Status::InUse => (1, 0),
            Status::Idle(secs) => (2, secs),
            Status::Unused(_) => (3, 0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppRow {
    /// The root process.
    pub id: ProcId,
    pub name: String,
    pub cpu: f64,
    /// RAM and swap.
    pub memory: u64,
    /// `None` where the machine will not say.
    pub gpu: Option<f64>,
    pub disk: Option<f64>,
    pub network: Option<f64>,
    pub status: Status,
    pub age: u64,
    pub ports: Vec<u16>,
    pub protected: Option<String>,
    pub processes: usize,
}

/// The sum of what is known, or `None` when nothing is.
fn known(app: &App, of: fn(&perch_proto::Process) -> Option<f64>) -> Option<f64> {
    app.processes.iter().filter_map(of).reduce(|a, b| a + b)
}

pub fn row(app: &App) -> Option<AppRow> {
    let root = app.processes.first()?;
    let status = match (app.unused, &app.protected, app.idle_for) {
        (Some(reason), None, _) => Status::Unused(reason),
        (_, Some(_), _) => Status::System,
        (_, _, Some(secs)) if secs >= IDLE_AFTER_SECS => Status::Idle(secs),
        _ => Status::InUse,
    };
    Some(AppRow {
        id: root.id,
        name: app.name.clone(),
        cpu: app.processes.iter().map(|p| p.cpu).sum(),
        memory: app.processes.iter().map(|p| p.rss + p.swap).sum(),
        gpu: known(app, |p| p.gpu),
        disk: known(app, |p| p.io.map(|io| io.read + io.write)),
        network: known(app, |p| p.net.map(|net| net.down + net.up)),
        status,
        age: root.age,
        ports: app.ports.clone(),
        protected: app.protected.clone(),
        processes: app.processes.len(),
    })
}

pub fn rows(list: &AppList) -> Vec<AppRow> {
    list.apps.iter().filter_map(row).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Mine,
    System,
}

impl Filter {
    pub fn from_name(name: &str) -> Filter {
        match name {
            "mine" => Filter::Mine,
            "system" => Filter::System,
            _ => Filter::All,
        }
    }

    pub fn takes(self, protected: bool) -> bool {
        match self {
            Filter::All => true,
            Filter::Mine => !protected,
            Filter::System => protected,
        }
    }
}

/// Whether the app's name, command or a port holds `query`.
pub fn matches(app: &App, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || app.name.to_lowercase().contains(&query)
        || app
            .processes
            .iter()
            .any(|p| p.command.to_lowercase().contains(&query))
        || app.ports.iter().any(|p| format!(":{p}").contains(&query))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Status,
    Age,
    Port,
}

/// Smaller first. Ties go by name and then by process, so that rows never dance.
pub fn compare(a: &AppRow, b: &AppRow, by: Sort) -> Ordering {
    let known = |v: Option<f64>| v.unwrap_or(-1.0);
    let order = match by {
        Sort::Name => Ordering::Equal,
        Sort::Cpu => a.cpu.total_cmp(&b.cpu),
        Sort::Memory => a.memory.cmp(&b.memory),
        Sort::Gpu => known(a.gpu).total_cmp(&known(b.gpu)),
        Sort::Disk => known(a.disk).total_cmp(&known(b.disk)),
        Sort::Network => known(a.network).total_cmp(&known(b.network)),
        Sort::Status => a.status.rank().cmp(&b.status.rank()),
        Sort::Age => a.age.cmp(&b.age),
        Sort::Port => a.ports.first().cmp(&b.ports.first()),
    };
    order
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(|| a.id.cmp(&b.id))
}

/// `40 s`, `6 min`, `5 h`, `2 days`: the largest unit alone.
pub fn age(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        86_400..172_800 => "1 day".to_string(),
        _ => format!("{} days", seconds / 86_400),
    }
}

/// The unused apps and the memory they hold.
pub fn unused(list: &AppList) -> (Vec<String>, u64) {
    let rows = rows(list);
    let unused = rows
        .iter()
        .filter(|r| matches!(r.status, Status::Unused(_)));
    let names = unused.clone().map(|r| r.name.clone()).collect();
    (names, unused.map(|r| r.memory).sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    fn list() -> AppList {
        let mut list = fixtures::apps();
        list.apps[0].idle_for = Some(14 * 60);
        list.apps[2].unused = Some(IdleReason::TerminalClosed);
        list.apps[0].ports = vec![4567];
        list
    }

    #[test]
    fn status_says_what_the_app_is_doing() {
        let rows = rows(&list());
        let labels: Vec<_> = rows.iter().take(3).map(|r| r.status.label()).collect();
        assert_eq!(labels, ["Idle 14 min", "System", "Unused"]);
        let mut brief = list();
        brief.apps[0].idle_for = Some(60);
        assert_eq!(row(&brief.apps[0]).unwrap().status, Status::InUse);
    }

    #[test]
    fn the_filters_and_the_search_narrow_the_rows() {
        let list = list();
        let all = rows(&list);
        let count = |f: Filter| {
            all.iter()
                .filter(|r| f.takes(r.protected.is_some()))
                .count()
        };
        assert_eq!(
            count(Filter::Mine) + count(Filter::System),
            count(Filter::All)
        );
        assert_eq!(count(Filter::System), 1);
        let found = |q: &str| list.apps.iter().filter(|a| matches(a, q)).count();
        assert_eq!(found(":4567"), 1);
        assert_eq!(found("FIREFOX"), 1);
        assert_eq!(found("no such thing"), 0);
    }

    #[test]
    fn every_column_orders_the_rows_the_same_way_every_time() {
        let mut rows = rows(&list());
        rows.sort_by(|a, b| compare(a, b, Sort::Memory).reverse());
        assert_eq!(rows[0].name, "Firefox");
        rows.sort_by(|a, b| compare(a, b, Sort::Status).reverse());
        assert_eq!(rows[0].status.label(), "Unused");
        rows.sort_by(|a, b| compare(a, b, Sort::Name));
        assert!(rows
            .windows(2)
            .all(|w| w[0].name.to_lowercase() <= w[1].name.to_lowercase()));
    }

    #[test]
    fn ages_use_one_unit() {
        let ages: Vec<_> = [40, 420, 18_000, 90_000, 200_000].map(age).to_vec();
        assert_eq!(ages, ["40 s", "7 min", "5 h", "1 day", "2 days"]);
    }
}
