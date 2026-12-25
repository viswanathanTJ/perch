//! What a graph shows, taken from the recorded history, and its scales.
use super::palette::{app_ink, tell_apart, Ink};
use crate::format::{self, Units};
use perch_proto::{AppHistory, CardKind, History, ProcId, Series, HISTORY_POINTS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Percent,
    Bytes,
    Rate,
    Celsius,
    Watts,
}

impl Unit {
    pub fn format(self, value: f64, units: Units) -> String {
        match self {
            Unit::Percent => percent(value),
            Unit::Bytes => format::bytes(value.max(0.0) as u64),
            Unit::Rate => format::rate_cell(value, units.rate, units.decimals),
            Unit::Celsius => format!("{value:.0} °C"),
            Unit::Watts => format!("{value:.1} W"),
        }
    }
}

/// `7.1%` below ten, `19%` above.
pub fn percent(value: f64) -> String {
    if value < 9.95 {
        format!("{value:.1}%")
    } else {
        format!("{value:.0}%")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub name: String,
    pub ink: Ink,
    pub values: Series,
    /// Drawn without a fill, over the others.
    pub bare: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    /// From the bottom of a stack upwards.
    pub lines: Vec<Line>,
    pub stacked: bool,
    pub unit: Unit,
    /// The top of the scale, where the data has a natural one.
    pub max: Option<f64>,
    pub end_ms: u64,
    pub span_secs: u64,
}

impl Chart {
    fn new(history: &History, unit: Unit, lines: Vec<Line>) -> Chart {
        Chart {
            lines,
            stacked: false,
            unit,
            max: None,
            end_ms: history.end_ms,
            span_secs: history.range.seconds(),
        }
    }

    /// Unix milliseconds of point `i`.
    pub fn time_ms(&self, i: usize) -> u64 {
        let step = self.span_secs as f64 * 1000.0 / HISTORY_POINTS as f64;
        let back = (HISTORY_POINTS - 1).saturating_sub(i) as f64 * step;
        self.end_ms.saturating_sub(back as u64)
    }

    /// Each line's lower and upper edge at every point: stacked, or each from zero.
    pub fn layers(&self) -> Vec<(Series, Series)> {
        let mut base: Vec<Option<f32>> = vec![None; HISTORY_POINTS];
        self.lines
            .iter()
            .map(|line| {
                let at = |i: usize| line.values.get(i).copied().flatten();
                if !self.stacked {
                    let zero = (0..HISTORY_POINTS).map(|i| at(i).map(|_| 0.0));
                    return (zero.collect(), (0..HISTORY_POINTS).map(at).collect());
                }
                let lower = base.clone();
                for (i, sum) in base.iter_mut().enumerate() {
                    if let Some(v) = at(i) {
                        *sum = Some(sum.unwrap_or(0.0) + v);
                    }
                }
                let floor = lower
                    .iter()
                    .zip(&base)
                    .map(|(l, u)| u.map(|_| l.unwrap_or(0.0)));
                (floor.collect(), base.clone())
            })
            .collect()
    }

    /// The top of the scale in this chart's own units, and how many steps lead to it.
    pub fn scale(&self, units: Units) -> (f64, u32) {
        if let Some(max) = self.max {
            return (max, 4);
        }
        let peak = self
            .layers()
            .iter()
            .flat_map(|(_, upper)| upper.iter().flatten())
            .fold(0.0_f64, |m, &v| m.max(f64::from(v)));
        // Round numbers in the unit the axis is written in.
        let (per_unit, floor) = match self.unit {
            Unit::Percent => (1.0, 8.0),
            Unit::Celsius => (1.0, 40.0),
            Unit::Watts => (1.0, 8.0),
            Unit::Bytes => (binary_unit(peak), 1.0),
            Unit::Rate => {
                let bits = if units.rate == perch_proto::RateUnit::Bits {
                    8.0
                } else {
                    1.0
                };
                let shown = peak * bits;
                let unit: f64 = if shown >= 1e6 { 1e6 } else { 1e3 };
                (unit / bits, if unit >= 1e6 { 1.0 } else { 4.0 })
            }
        };
        // The whole machine cannot pass 100 %, so neither does the scale.
        if self.unit == Unit::Percent && (80.0..=100.5).contains(&peak) {
            return (100.0, 4);
        }
        let (top, steps) = nice((peak / per_unit * 1.05).max(floor));
        (top * per_unit, steps)
    }
}

fn binary_unit(value: f64) -> f64 {
    let mut unit = 1.0;
    while value / unit >= 1024.0 {
        unit *= 1024.0;
    }
    unit
}

/// A round top at or above `max`, reached in two to five round steps.
pub fn nice(max: f64) -> (f64, u32) {
    let max = if max.is_finite() && max > 0.0 {
        max
    } else {
        1.0
    };
    let power = 10_f64.powf((max / 4.0).log10().floor());
    let quarter = max / 4.0 / power;
    let step = power
        * [1.0, 2.0, 2.5, 5.0, 10.0]
            .into_iter()
            .find(|&s| quarter <= s + 1e-9)
            .unwrap_or(10.0);
    let steps = (max / step - 1e-6).ceil().max(1.0) as u32;
    (step * f64::from(steps), steps)
}

/// Whole minutes on the clock between the start and the end of the graph, each with where
/// it falls, 0 to 1. `offset` is the local time zone's seconds east of UTC.
pub fn ticks(end_ms: u64, span_secs: u64, offset: i64, narrow: bool) -> Vec<(f64, String)> {
    let step: i64 = match span_secs {
        0..=300 => 60,
        301..=3600 => 600,
        _ => 7200,
    };
    let step = if narrow { step * 2 } else { step };
    let end = (end_ms / 1000) as i64 + offset;
    let start = end - span_secs as i64;
    let mut at = end.div_euclid(step) * step;
    let mut out = Vec::new();
    while at > start {
        let place = (at - start) as f64 / span_secs as f64;
        out.push((place, clock(at, false)));
        at -= step;
    }
    out
}

/// `17:28`, or `17:28:05`, from seconds since midnight UTC in any day.
pub fn clock(local_secs: i64, seconds: bool) -> String {
    let day = local_secs.rem_euclid(86_400);
    let (h, m, s) = (day / 3600, day / 60 % 60, day % 60);
    if seconds {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}")
    }
}

fn line(name: &str, ink: Ink, values: &Series) -> Line {
    Line {
        name: name.to_string(),
        ink,
        values: values.clone(),
        bare: false,
    }
}

fn bare(name: &str, ink: Ink, values: &Series) -> Line {
    Line {
        bare: true,
        ..line(name, ink, values)
    }
}

/// The colours for sensors, in the order they come.
const SENSOR_INKS: [Ink; 6] = [
    Ink::Gpu,
    Ink::App(5),
    Ink::Disk,
    Ink::Battery,
    Ink::App(7),
    Ink::App(6),
];

/// The whole machine's graph for one resource. `None` when nothing was ever recorded.
pub fn total(kind: CardKind, history: &History, mem_total: u64) -> Option<Chart> {
    let chart = match kind {
        CardKind::Cpu => Chart::new(
            history,
            Unit::Percent,
            vec![line("CPU in use", Ink::Cpu, &history.cpu)],
        ),
        CardKind::Memory => {
            let lines = vec![
                line("Used by apps", Ink::Memory, &history.mem_used),
                line(
                    "Cache, given back when needed",
                    Ink::Cache,
                    &history.mem_cached,
                ),
            ];
            let mut chart = Chart::new(history, Unit::Bytes, lines);
            chart.stacked = true;
            chart.max = (mem_total > 0).then_some(mem_total as f64);
            chart
        }
        CardKind::Gpu => Chart::new(
            history,
            Unit::Percent,
            vec![line("GPU in use", Ink::Gpu, &history.gpu)],
        ),
        CardKind::Disk => Chart::new(
            history,
            Unit::Rate,
            vec![
                line("Reading", Ink::Disk, &history.disk_read),
                bare("Writing", Ink::Write, &history.disk_write),
            ],
        ),
        CardKind::Network => Chart::new(
            history,
            Unit::Rate,
            vec![
                line("Download", Ink::Network, &history.net_down),
                bare("Upload", Ink::Upload, &history.net_up),
            ],
        ),
        CardKind::Temperature => {
            let lines = history
                .temperatures
                .iter()
                .zip(SENSOR_INKS.into_iter().cycle())
                .map(|(s, ink)| bare(&s.label, ink, &s.values))
                .collect();
            let mut chart = Chart::new(history, Unit::Celsius, lines);
            chart.max = Some(100.0);
            chart
        }
        CardKind::Battery => Chart::new(
            history,
            Unit::Watts,
            vec![line("Power use", Ink::Battery, &history.battery_watts)],
        ),
        CardKind::Apps => return None,
    };
    let recorded = chart
        .lines
        .iter()
        .any(|l| l.values.iter().any(Option::is_some));
    recorded.then_some(chart)
}

/// An app's own series for a resource. Heat and power are judged by CPU use.
pub fn of_app(app: &AppHistory, kind: CardKind) -> &Series {
    match kind {
        CardKind::Memory => &app.memory,
        CardKind::Gpu => &app.gpu,
        CardKind::Disk => &app.disk,
        CardKind::Network => &app.network,
        CardKind::Cpu | CardKind::Temperature | CardKind::Battery | CardKind::Apps => &app.cpu,
    }
}

pub fn app_unit(kind: CardKind) -> Unit {
    match kind {
        CardKind::Memory => Unit::Bytes,
        CardKind::Disk | CardKind::Network => Unit::Rate,
        _ => Unit::Percent,
    }
}

/// The `shown` biggest apps over the range, stacked, and all the others as one.
pub fn by_app(kind: CardKind, history: &History, shown: usize) -> Chart {
    let weight = |a: &&AppHistory| -> f64 {
        of_app(a, kind)
            .iter()
            .flatten()
            .map(|&v| f64::from(v))
            .sum()
    };
    let mut apps: Vec<&AppHistory> = history.apps.iter().filter(|a| weight(a) > 0.0).collect();
    apps.sort_by(|a, b| weight(b).total_cmp(&weight(a)).then(a.name.cmp(&b.name)));
    let rest = apps.split_off(shown.min(apps.len()));
    let mut lines = Vec::new();
    if !rest.is_empty() {
        let values = (0..HISTORY_POINTS)
            .map(|i| {
                rest.iter()
                    .filter_map(|a| of_app(a, kind).get(i).copied().flatten())
                    .reduce(|a, b| a + b)
            })
            .collect();
        lines.push(line("Everything else", Ink::Rest, &values));
    }
    tell_apart(apps.iter().map(|a| a.name.as_str()));
    lines.extend(
        apps.iter()
            .rev()
            .map(|a| line(&a.name, app_ink(&a.name), of_app(a, kind))),
    );
    let mut chart = Chart::new(history, app_unit(kind), lines);
    chart.stacked = true;
    chart
}

/// One app's graph on its own, in the colour of the resource.
pub fn app_chart(history: &History, id: ProcId, kind: CardKind) -> Option<Chart> {
    let app = history.apps.iter().find(|a| a.id == id)?;
    let (name, ink) = match kind {
        CardKind::Memory => ("Memory", Ink::Memory),
        _ => ("CPU", Ink::Cpu),
    };
    let lines = vec![line(name, ink, of_app(app, kind))];
    Some(Chart::new(history, app_unit(kind), lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::{fixtures, Range};

    fn history() -> History {
        fixtures::history(Range::FiveMinutes)
    }

    #[test]
    fn scales_end_on_round_numbers() {
        assert_eq!(nice(42.0), (60.0, 3));
        assert_eq!(nice(100.0), (100.0, 4));
        assert_eq!(nice(15.0), (15.0, 3));
        assert_eq!(nice(6.3), (8.0, 4));
        assert_eq!(nice(0.0), (1.0, 4));
        let mut chart = total(CardKind::Disk, &history(), 0).unwrap();
        chart.lines = vec![line("", Ink::Disk, &vec![Some(4.3e6)])];
        let (top, steps) = chart.scale(Units::default());
        assert_eq!((top, steps), (6e6, 3));
        let mut cpu = total(CardKind::Cpu, &history(), 0).unwrap();
        for full in [81.0, 96.0, 100.0] {
            cpu.lines = vec![line("", Ink::Cpu, &vec![Some(full)])];
            assert_eq!(cpu.scale(Units::default()), (100.0, 4));
        }
    }

    #[test]
    fn ticks_fall_on_whole_minutes_of_local_time() {
        // 01:02:30 UTC, five and a half hours east.
        let out = ticks(3_750_000, 300, 19_800, false);
        let labels: Vec<_> = out.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["06:32", "06:31", "06:30", "06:29", "06:28"]);
        assert!(out.iter().all(|(place, _)| (0.0..=1.0).contains(place)));
        assert_eq!(ticks(3_750_000, 12 * 3600, 0, false).len(), 6);
    }

    #[test]
    fn a_stack_adds_up_and_keeps_its_gaps() {
        let mut chart = total(CardKind::Memory, &history(), 16 << 30).unwrap();
        chart.lines[0].values[3] = None;
        chart.lines[1].values[3] = None;
        chart.lines[0].values[4] = None;
        let layers = chart.layers();
        assert_eq!(layers[1].1[3], None);
        assert_eq!(layers[1].1[4], chart.lines[1].values[4]);
        let both = chart.lines[0].values[5].unwrap() + chart.lines[1].values[5].unwrap();
        assert_eq!(layers[1].1[5], Some(both));
        assert_eq!(layers[1].0[5], chart.lines[0].values[5]);
    }

    #[test]
    fn by_app_puts_the_biggest_on_top_and_the_rest_together() {
        let chart = by_app(CardKind::Memory, &history(), 2);
        let names: Vec<_> = chart.lines.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Everything else", "VS Code", "Firefox"]);
        assert!(chart.stacked);
    }

    #[test]
    fn a_part_that_recorded_nothing_has_no_graph() {
        let mut h = history();
        h.gpu = vec![None; HISTORY_POINTS];
        assert_eq!(total(CardKind::Gpu, &h, 0), None);
        assert!(total(CardKind::Cpu, &h, 0).is_some());
    }
}
