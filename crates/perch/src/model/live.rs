//! Keeping the five minute graphs moving between fetches, from what every refresh reads
//! anyway. A `GetHistory` reply is large, so it is asked for seldom.
use perch_proto::*;
use std::collections::HashMap;

/// Points pushed at once. A longer gap is not ours to fill: ask the service again.
const MOST: u64 = 4;

pub struct Reading<'a> {
    pub totals: &'a Totals,
    pub apps: &'a AppList,
    /// Only while it is being read, so that nothing long gone passes for new.
    pub hardware: Option<&'a Hardware>,
}

/// Puts the points that are due by `now_ms` at the end. `false` when the history is too
/// old for that.
pub fn advance(history: &mut History, now_ms: u64, now: &Reading) -> bool {
    let width = history.range.seconds() * 1000 / HISTORY_POINTS as u64;
    let due = now_ms.saturating_sub(history.end_ms) / width;
    if due > MOST {
        return false;
    }
    for _ in 0..due {
        push_point(history, now);
    }
    history.end_ms += due * width;
    true
}

fn push(series: &mut Series, value: Option<f64>) {
    if !series.is_empty() {
        series.remove(0);
        series.push(value.map(|v| v as f32));
    }
}

fn push_point(history: &mut History, now: &Reading) {
    let t = now.totals;
    push(&mut history.cpu, Some(t.cpu.used));
    push(&mut history.mem_used, Some(t.mem_used as f64));
    push(&mut history.mem_cached, Some(t.mem_cached as f64));
    push(&mut history.disk_read, Some(t.disk_read));
    push(&mut history.disk_write, Some(t.disk_write));
    push(&mut history.net_down, Some(t.net_down));
    push(&mut history.net_up, Some(t.net_up));
    push(&mut history.battery_watts, t.battery.and_then(|b| b.watts));
    let gpu = now
        .hardware
        .and_then(|h| h.gpus.iter().find_map(|g| g.busy_pct));
    push(&mut history.gpu, gpu);
    for (i, thread) in history.threads.iter_mut().enumerate() {
        let busy = now.hardware.and_then(|h| h.cpu.per_thread.get(i).copied());
        push(thread, busy);
    }
    for sensor in &mut history.temperatures {
        let read = now
            .hardware
            .and_then(|h| h.sensors.iter().find(|s| s.label == sensor.label))
            .map(|s| s.value);
        // The processor's is in the totals too, which every page has.
        let read = read.or_else(|| t.temp_c.filter(|_| sensor.label == "Processor"));
        push(&mut sensor.values, read);
    }
    push_apps(history, now.apps);
}

fn push_apps(history: &mut History, apps: &AppList) {
    let mut running: HashMap<ProcId, &App> = apps
        .apps
        .iter()
        .filter_map(|a| Some((a.processes.first()?.id, a)))
        .collect();
    for app in &mut history.apps {
        let read = running.remove(&app.id);
        push_app(app, read);
    }
    // Started since the fetch.
    for (id, read) in running {
        let gap = vec![None; HISTORY_POINTS];
        let mut app = AppHistory {
            id,
            name: read.name.clone(),
            cpu: gap.clone(),
            memory: gap.clone(),
            gpu: gap.clone(),
            disk: gap.clone(),
            network: gap,
        };
        push_app(&mut app, Some(read));
        history.apps.push(app);
    }
}

fn push_app(history: &mut AppHistory, app: Option<&App>) {
    let sum = |of: fn(&Process) -> Option<f64>| {
        let mut values = app?.processes.iter().filter_map(of).peekable();
        values.peek()?;
        Some(values.sum())
    };
    push(&mut history.cpu, sum(|p| Some(p.cpu)));
    push(&mut history.memory, sum(|p| Some((p.rss + p.swap) as f64)));
    push(&mut history.gpu, sum(|p| p.gpu));
    push(
        &mut history.disk,
        sum(|p| p.io.map(|io| io.read + io.write)),
    );
    push(&mut history.network, sum(|p| p.net.map(|n| n.down + n.up)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    fn history() -> History {
        let empty = vec![None; HISTORY_POINTS];
        History {
            range: Range::FiveMinutes,
            end_ms: 1_000_000,
            cpu: empty.clone(),
            threads: vec![empty.clone()],
            mem_used: empty.clone(),
            mem_cached: empty.clone(),
            gpu: empty.clone(),
            disk_read: empty.clone(),
            disk_write: empty.clone(),
            net_down: empty.clone(),
            net_up: empty.clone(),
            battery_watts: empty,
            temperatures: Vec::new(),
            apps: Vec::new(),
        }
    }

    #[test]
    fn points_are_added_as_they_fall_due() {
        let (totals, apps) = (fixtures::totals(), fixtures::apps());
        let now = Reading {
            totals: &totals,
            apps: &apps,
            hardware: None,
        };
        let mut history = history();
        // Not due yet, after two seconds of a point of two and a half.
        assert!(advance(&mut history, 1_002_000, &now));
        assert_eq!(
            (history.end_ms, history.cpu.last()),
            (1_000_000, Some(&None))
        );

        assert!(advance(&mut history, 1_004_000, &now));
        assert_eq!(history.end_ms, 1_002_500);
        assert_eq!(history.cpu.len(), HISTORY_POINTS);
        assert_eq!(history.cpu.last(), Some(&Some(totals.cpu.used as f32)));
        // What nobody read stays a gap.
        assert_eq!(history.threads[0].last(), Some(&None));
        assert_eq!(history.apps.len(), apps.apps.len());
        let first = &apps.apps[0];
        let id = first.processes[0].id;
        let app = history.apps.iter().find(|a| a.id == id).unwrap();
        let memory: u64 = first.processes.iter().map(|p| p.rss + p.swap).sum();
        assert_eq!(app.memory.last(), Some(&Some(memory as f32)));

        assert!(!advance(&mut history, 1_100_000, &now));
        assert_eq!(history.end_ms, 1_002_500);
    }
}
