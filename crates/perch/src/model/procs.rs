//! The Processes table: one row per process, out of the apps the daemon already sends.
use perch_proto::{AppList, ProcId, Process};
use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct ProcRow {
    pub id: ProcId,
    /// The process's own name, wrappers included.
    pub name: String,
    /// The app it belongs to.
    pub app: String,
    pub cpu: f64,
    /// RAM and swap.
    pub memory: u64,
    /// `None` where the machine will not say.
    pub gpu: Option<f64>,
    pub disk: Option<f64>,
    pub network: Option<f64>,
    pub age: u64,
    pub command: String,
    pub folder: Option<String>,
    pub user: String,
    pub threads: u32,
    pub ppid: u32,
    /// The name of the parent, when it is one of the listed processes.
    pub parent: Option<String>,
    /// Why Stop is refused, which holds for every process of a protected app.
    pub protected: Option<String>,
}

fn row(p: &Process, app: &str, protected: &Option<String>, names: &HashMap<u32, &str>) -> ProcRow {
    ProcRow {
        id: p.id,
        name: p.name.clone(),
        app: app.to_string(),
        cpu: p.cpu,
        memory: p.rss + p.swap,
        gpu: p.gpu,
        disk: p.io.map(|io| io.read + io.write),
        network: p.net.map(|net| net.down + net.up),
        age: p.age,
        command: p.command.clone(),
        folder: p.cwd.clone(),
        user: p.user.clone(),
        threads: p.threads,
        ppid: p.ppid,
        parent: names.get(&p.ppid).map(|n| n.to_string()),
        protected: protected.clone(),
    }
}

pub fn rows(list: &AppList) -> Vec<ProcRow> {
    let all = list.apps.iter().flat_map(|a| &a.processes);
    let names: HashMap<u32, &str> = all.map(|p| (p.id.pid, p.name.as_str())).collect();
    let names = &names;
    list.apps
        .iter()
        .flat_map(|a| {
            a.processes
                .iter()
                .map(move |p| row(p, &a.name, &a.protected, names))
        })
        .collect()
}

pub fn count(list: &AppList) -> usize {
    list.apps.iter().map(|a| a.processes.len()).sum()
}

/// Whether the name, PID, app or command holds `query`.
pub fn matches(row: &ProcRow, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || row.name.to_lowercase().contains(&query)
        || row.id.pid.to_string().contains(&query)
        || row.app.to_lowercase().contains(&query)
        || row.command.to_lowercase().contains(&query)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcSort {
    Name,
    Pid,
    App,
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Age,
}

/// Smaller first. Ties go by process, so that rows never dance.
pub fn compare(a: &ProcRow, b: &ProcRow, by: ProcSort) -> Ordering {
    let known = |v: Option<f64>| v.unwrap_or(-1.0);
    let text = |a: &str, b: &str| {
        let lower = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<String>();
        lower(a).cmp(&lower(b))
    };
    let order = match by {
        ProcSort::Name => text(&a.name, &b.name),
        ProcSort::Pid => Ordering::Equal,
        ProcSort::App => text(&a.app, &b.app),
        ProcSort::Cpu => a.cpu.total_cmp(&b.cpu),
        ProcSort::Memory => a.memory.cmp(&b.memory),
        ProcSort::Gpu => known(a.gpu).total_cmp(&known(b.gpu)),
        ProcSort::Disk => known(a.disk).total_cmp(&known(b.disk)),
        ProcSort::Network => known(a.network).total_cmp(&known(b.network)),
        ProcSort::Age => a.age.cmp(&b.age),
    };
    order.then_with(|| a.id.cmp(&b.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    #[test]
    fn every_process_is_a_row_of_its_app() {
        let list = fixtures::apps();
        let rows = rows(&list);
        assert_eq!(rows.len(), count(&list));
        assert!(rows.len() > list.apps.len());
        let child = &rows[1];
        assert_eq!(child.app, list.apps[0].name);
        assert_eq!(child.name, list.apps[0].processes[1].name);
    }

    #[test]
    fn a_parent_is_named_only_when_it_is_listed() {
        let mut list = fixtures::apps();
        let root = list.apps[0].processes[0].clone();
        list.apps[0].processes[1].ppid = root.id.pid;
        list.apps[0].processes[2].ppid = 999_999;
        let rows = rows(&list);
        assert_eq!(rows[1].parent.as_deref(), Some(root.name.as_str()));
        assert_eq!(rows[2].parent, None);
    }

    #[test]
    fn the_filter_takes_name_pid_app_and_command() {
        let list = fixtures::apps();
        let row = &rows(&list)[1];
        for query in [
            row.name.to_uppercase(),
            row.id.pid.to_string(),
            row.app.clone(),
            row.command.clone(),
        ] {
            assert!(matches(row, &query), "{query}");
        }
        assert!(!matches(row, "nothing like this"));
    }

    #[test]
    fn sorting_is_stable_between_equals() {
        let list = fixtures::apps();
        let mut rows = rows(&list);
        rows.iter_mut().for_each(|r| r.cpu = 1.0);
        rows.sort_by(|a, b| compare(a, b, ProcSort::Cpu));
        assert!(rows.windows(2).all(|w| w[0].id < w[1].id));
    }
}
