//! What the graphs draw: 120 averages for each range, kept all the time.
//!
//! Times are milliseconds of `CLOCK_BOOTTIME`, which runs while the computer sleeps, so
//! sleep shows as a gap rather than as a short stretch.

use perch_proto::{ProcId, Range, HISTORY_POINTS};
use serde::{Serialize, Serializer};
use std::collections::HashMap;

const POINTS: u64 = HISTORY_POINTS as u64;
const RANGES: usize = Range::ALL.len();
/// Apps kept, running ones first. At most about 4 KB each.
const APPS: usize = 256;
/// An app that has ended stays while it is among this many biggest of a range.
const BIGGEST: usize = 8;
/// The longest apps go unsampled while nobody looks.
pub const APPS_EVERY_MS: u64 = 60_000;

/// Milliseconds since boot, counting the time asleep.
pub fn boot_ms() -> u64 {
    // SAFETY: clock_gettime only fills in the struct it is given.
    unsafe {
        let mut time: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time);
        time.tv_sec as u64 * 1000 + time.tv_nsec as u64 / 1_000_000
    }
}

fn width(range: usize) -> u64 {
    Range::ALL[range].seconds() * 1000 / POINTS
}

/// A value of 0 or more in 16 bits: the top of an `f32`, within 0.4 %.
fn pack(value: Option<f32>) -> u16 {
    match value {
        Some(v) if v.is_finite() => (v.max(0.0).to_bits() >> 15) as u16,
        _ => u16::MAX,
    }
}

fn unpack(packed: u16) -> Option<f32> {
    (packed != u16::MAX).then(|| f32::from_bits(u32::from(packed) << 15))
}

/// What one sample does to the buckets of each range.
struct Step {
    /// The bucket that is now full.
    close: [Option<u64>; RANGES],
    /// Buckets passed over since, which this sample was measured across.
    fill: [std::ops::Range<u64>; RANGES],
}

/// The moments a set of series was sampled at.
#[derive(Default)]
struct Timeline {
    /// The bucket being filled, per range.
    current: [u64; RANGES],
    /// Which of the finished buckets have data, a bit per slot.
    present: [u128; RANGES],
    last_ms: Option<u64>,
}

impl Timeline {
    /// A sample at `now`, taken every `expected` milliseconds or less. It stands for
    /// the whole time since the one before, unless that was far longer: then the
    /// computer slept, and the time between stays empty.
    fn step(&mut self, now: u64, expected: u64) -> Step {
        let covers = self
            .last_ms
            .filter(|&last| now.saturating_sub(last) <= expected * 2 + 5_000);
        let mut step = Step {
            close: [None; RANGES],
            fill: std::array::from_fn(|_| 0..0),
        };
        for range in 0..RANGES {
            let bucket = now / width(range);
            let current = self.current[range];
            if self.last_ms.is_some() && bucket > current {
                step.close[range] = Some(current);
                self.present[range] |= 1 << (current % POINTS);
                let from = (current + 1).max(bucket.saturating_sub(POINTS - 1));
                let covered = covers.map_or(bucket, |last| last / width(range) + 1);
                for passed in from..bucket {
                    let bit = 1u128 << (passed % POINTS);
                    if passed >= covered {
                        self.present[range] |= bit;
                    } else {
                        self.present[range] &= !bit;
                    }
                }
                step.fill[range] = from.max(covered)..bucket;
            }
            self.current[range] = bucket.max(current);
        }
        self.last_ms = Some(now);
        step
    }
}

#[derive(Default)]
struct Line {
    sum: [f32; RANGES],
    count: [u16; RANGES],
    /// Allocated once there is something other than 0 to keep.
    ring: [Option<Box<[u16; HISTORY_POINTS]>>; RANGES],
}

impl Line {
    /// A line that begins after its timeline did: what came before is unknown, not 0.
    fn late() -> Line {
        Line {
            ring: std::array::from_fn(|_| Some(Box::new([u16::MAX; HISTORY_POINTS]))),
            ..Line::default()
        }
    }

    fn average(&self, range: usize) -> Option<f32> {
        (self.count[range] > 0).then(|| self.sum[range] / f32::from(self.count[range]))
    }

    fn write(&mut self, range: usize, bucket: u64, value: Option<f32>) {
        let packed = pack(value);
        if packed == 0 && self.ring[range].is_none() {
            return;
        }
        let ring = self.ring[range].get_or_insert_with(|| Box::new([0; HISTORY_POINTS]));
        ring[(bucket % POINTS) as usize] = packed;
    }

    fn record(&mut self, step: &Step, value: Option<f32>) {
        for range in 0..RANGES {
            if let Some(full) = step.close[range] {
                self.write(range, full, self.average(range));
                for passed in step.fill[range].clone() {
                    self.write(range, passed, value);
                }
                (self.sum[range], self.count[range]) = (0.0, 0);
            }
            if let Some(value) = value {
                self.sum[range] += value;
                self.count[range] = self.count[range].saturating_add(1);
            }
        }
    }

    fn at(&self, timeline: &Timeline, range: usize, bucket: u64, live: bool) -> Option<f32> {
        let current = timeline.current[range];
        if bucket >= current {
            (bucket == current || live).then(|| self.average(range))?
        } else if current - bucket >= POINTS
            || timeline.present[range] & (1 << (bucket % POINTS)) == 0
        {
            None
        } else {
            match &self.ring[range] {
                Some(ring) => unpack(ring[(bucket % POINTS) as usize]),
                None => Some(0.0),
            }
        }
    }

    /// The area under the buckets up to `end`, to rank apps by.
    fn total(&self, timeline: &Timeline, range: usize, end: u64) -> f64 {
        // Never anything but 0, as most apps' disk or network: nothing to add up.
        if self.ring[range].is_none() && self.sum[range] == 0.0 {
            return 0.0;
        }
        let buckets = end.saturating_sub(POINTS - 1)..=end;
        buckets
            .filter_map(|bucket| self.at(timeline, range, bucket, false))
            .map(f64::from)
            .sum()
    }
}

/// One refresh of the numbers of the whole machine.
#[derive(Debug, Default, Clone)]
pub struct Sample {
    pub cpu: f32,
    pub threads: Vec<f32>,
    pub mem_used: f32,
    pub mem_cached: f32,
    pub gpu: Option<f32>,
    pub disk_read: f32,
    pub disk_write: f32,
    pub net_down: f32,
    pub net_up: f32,
    pub battery_watts: Option<f32>,
    /// Labelled as in `Hardware::sensors`.
    pub temperatures: Vec<(String, f32)>,
}

impl Sample {
    fn fixed(&self) -> [Option<f32>; 9] {
        [
            Some(self.cpu),
            Some(self.mem_used),
            Some(self.mem_cached),
            self.gpu,
            Some(self.disk_read),
            Some(self.disk_write),
            Some(self.net_down),
            Some(self.net_up),
            self.battery_watts,
        ]
    }
}

/// One app at one scan.
#[derive(Debug, Clone)]
pub struct AppSample {
    pub id: ProcId,
    pub name: String,
    /// CPU, memory, GPU, disk and network, in the units of `Totals`.
    pub values: [f32; 5],
}

struct App {
    name: String,
    timeline: Timeline,
    lines: [Line; 5],
    running: bool,
}

#[derive(Default)]
pub struct Recorder {
    machine: Timeline,
    fixed: [Line; 9],
    threads: Vec<Line>,
    temperatures: Vec<(String, Line)>,
    apps: HashMap<ProcId, App>,
    apps_at: Option<u64>,
}

impl Recorder {
    /// The machine as a whole, sampled every `expected` milliseconds.
    pub fn record(&mut self, now: u64, expected: u64, sample: &Sample) {
        let first = self.machine.last_ms.is_none();
        let step = self.machine.step(now, expected);
        for (line, value) in self.fixed.iter_mut().zip(sample.fixed()) {
            line.record(&step, value);
        }
        let new = || {
            if first {
                Line::default()
            } else {
                Line::late()
            }
        };
        while self.threads.len() < sample.threads.len() {
            self.threads.push(new());
        }
        for (i, line) in self.threads.iter_mut().enumerate() {
            line.record(&step, sample.threads.get(i).copied());
        }
        for (label, _) in &sample.temperatures {
            if !self.temperatures.iter().any(|(known, _)| known == label) {
                self.temperatures.push((label.clone(), new()));
            }
        }
        for (label, line) in &mut self.temperatures {
            let now = sample.temperatures.iter().find(|t| t.0 == *label);
            line.record(&step, now.map(|t| t.1));
        }
    }

    /// Whether nothing has been recorded yet.
    pub fn is_empty(&self) -> bool {
        self.machine.last_ms.is_none()
    }

    /// Whether no scan has recorded the apps for too long.
    pub fn apps_due(&self, now: u64) -> bool {
        self.apps_at
            .is_none_or(|at| now.saturating_sub(at) >= APPS_EVERY_MS)
    }

    /// Every app running at `now`.
    pub fn record_apps(&mut self, now: u64, samples: Vec<AppSample>) {
        self.apps_at = Some(now);
        self.apps.values_mut().for_each(|a| a.running = false);
        for sample in samples {
            let app = self.apps.entry(sample.id).or_insert_with(|| App {
                name: String::new(),
                timeline: Timeline::default(),
                lines: Default::default(),
                running: true,
            });
            app.name = sample.name;
            app.running = true;
            let step = app.timeline.step(now, APPS_EVERY_MS);
            for (line, value) in app.lines.iter_mut().zip(sample.values) {
                line.record(&step, Some(value));
            }
        }
        self.forget(now);
    }

    /// Drops the apps that ended and were never big, and keeps the rest within bounds.
    fn forget(&mut self, now: u64) {
        if self.apps.values().any(|a| !a.running) {
            let mut kept = std::collections::HashSet::new();
            for range in 0..RANGES {
                let end = now / width(range);
                for line in 0..5 {
                    let mut totals: Vec<(f64, ProcId)> = self
                        .apps
                        .iter()
                        .map(|(&id, a)| (a.lines[line].total(&a.timeline, range, end), id))
                        .filter(|t| t.0 > 0.0)
                        .collect();
                    totals.sort_by(|a, b| b.0.total_cmp(&a.0));
                    kept.extend(totals.into_iter().take(BIGGEST).map(|t| t.1));
                }
            }
            self.apps.retain(|id, a| a.running || kept.contains(id));
        }
        if self.apps.len() > APPS {
            // Ended ones go first, then the smallest.
            let size = |a: &App| (a.running, a.lines[1].average(0).unwrap_or(0.0));
            let mut order: Vec<((bool, f32), ProcId)> =
                self.apps.iter().map(|(&id, a)| (size(a), id)).collect();
            order.sort_by(|a, b| b.0 .0.cmp(&a.0 .0).then(b.0 .1.total_cmp(&a.0 .1)));
            for (_, id) in order.into_iter().skip(APPS) {
                self.apps.remove(&id);
            }
        }
    }

    /// The JSON of a [`History`], written straight from what is kept: the reply for many
    /// apps is large, and building the structure first would show in the daemon's size.
    /// `end_ms` is the Unix time of `now`.
    pub fn json(&self, range: Range, now: u64, end_ms: u64) -> serde_json::Result<String> {
        let r = Range::ALL.iter().position(|&x| x == range).unwrap_or(0);
        // The last point is that of the latest sample.
        let last = self.machine.last_ms.unwrap_or(now);
        let view = |line, timeline, live| Points {
            line,
            timeline,
            range: r,
            end: last / width(r),
            live,
        };
        let line = |line| view(line, &self.machine, false);
        let mut apps: Vec<(ProcId, AppReply)> = self
            .apps
            .iter()
            .filter_map(|(&id, a)| {
                let of = |i: usize| view(&a.lines[i], &a.timeline, a.running);
                // Ended before this range began.
                of(1).any().then(|| {
                    let reply = AppReply {
                        id,
                        name: &a.name,
                        cpu: of(0),
                        memory: of(1),
                        gpu: of(2),
                        disk: of(3),
                        network: of(4),
                    };
                    (id, reply)
                })
            })
            .collect();
        apps.sort_by_key(|a| a.0);
        let series = self.fixed.len() + self.threads.len() + self.temperatures.len();
        let fixed = |i: usize| line(&self.fixed[i]);
        let reply = Reply {
            range,
            end_ms: end_ms.saturating_sub(now.saturating_sub(last)),
            cpu: fixed(0),
            threads: self.threads.iter().map(line).collect(),
            mem_used: fixed(1),
            mem_cached: fixed(2),
            gpu: fixed(3),
            disk_read: fixed(4),
            disk_write: fixed(5),
            net_down: fixed(6),
            net_up: fixed(7),
            battery_watts: fixed(8),
            temperatures: self
                .temperatures
                .iter()
                .map(|(label, l)| SensorReply {
                    label,
                    values: line(l),
                })
                .collect(),
            apps: apps.into_iter().map(|a| a.1).collect(),
        };
        // Room for all of it at once: growing would hold two copies for a moment.
        let series = series + reply.apps.len() * 5;
        let mut out = Vec::with_capacity(series * HISTORY_POINTS * BYTES_A_POINT + 1024);
        reply.serialize(&mut serde_json::Serializer::with_formatter(&mut out, Short))?;
        // Only ASCII and what serde_json escaped or passed through from a `str`.
        Ok(String::from_utf8(out).unwrap_or_default())
    }
}

/// The most a point is likely to take in the reply, such as `-1.234e-12,`. Room not
/// written to costs nothing.
const BYTES_A_POINT: usize = 16;

/// A point as written: four digits, which is finer than the 16 bits kept, and much
/// shorter.
struct Point(f32);

impl Serialize for Point {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let value = f64::from(self.0.max(0.0));
        if value == 0.0 {
            return serializer.serialize_u8(0);
        }
        // How many places to move the point for four digits to stand before it. Powers
        // of ten above 1 are exact, so the result has no stray digits.
        let places = value.log10().floor() as i32 - 3;
        let unit = 10f64.powi(places.abs());
        let value = if places > 0 {
            (value / unit).round() * unit
        } else {
            (value * unit).round() / unit
        };
        serializer.serialize_f64(value)
    }
}

/// Writes large numbers as `1.235e9` and round ones without `.0`, as bytes take up much
/// of a reply.
struct Short;

impl serde_json::ser::Formatter for Short {
    fn write_f64<W: ?Sized + std::io::Write>(
        &mut self,
        out: &mut W,
        value: f64,
    ) -> std::io::Result<()> {
        if value >= 1e5 {
            write!(out, "{value:e}")
        } else {
            write!(out, "{value}")
        }
    }
}

/// The 120 buckets of one line ending with `end`, as a `Series`. A line still being
/// sampled, only less often, keeps its latest value up to there.
struct Points<'a> {
    line: &'a Line,
    timeline: &'a Timeline,
    range: usize,
    end: u64,
    live: bool,
}

impl Points<'_> {
    fn each(&self) -> impl Iterator<Item = Option<f32>> + '_ {
        // Soon after boot some points would be from before bucket 0: those are empty, so
        // that the last one is always now.
        (1..=POINTS).map(|i| {
            let bucket = (self.end + i).checked_sub(POINTS)?;
            self.line.at(self.timeline, self.range, bucket, self.live)
        })
    }

    fn any(&self) -> bool {
        self.each().any(|p| p.is_some())
    }
}

impl Serialize for Points<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.each().map(|p| p.map(Point)))
    }
}

/// [`History`] with its series still to be worked out.
#[derive(Serialize)]
struct Reply<'a> {
    range: Range,
    end_ms: u64,
    cpu: Points<'a>,
    threads: Vec<Points<'a>>,
    mem_used: Points<'a>,
    mem_cached: Points<'a>,
    gpu: Points<'a>,
    disk_read: Points<'a>,
    disk_write: Points<'a>,
    net_down: Points<'a>,
    net_up: Points<'a>,
    battery_watts: Points<'a>,
    temperatures: Vec<SensorReply<'a>>,
    apps: Vec<AppReply<'a>>,
}

#[derive(Serialize)]
struct SensorReply<'a> {
    label: &'a str,
    values: Points<'a>,
}

#[derive(Serialize)]
struct AppReply<'a> {
    id: ProcId,
    name: &'a str,
    cpu: Points<'a>,
    memory: Points<'a>,
    gpu: Points<'a>,
    disk: Points<'a>,
    network: Points<'a>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::{History, Series};

    impl Recorder {
        /// The reply as a client reads it.
        fn read(&self, range: Range, now: u64, end_ms: u64) -> History {
            serde_json::from_str(&self.json(range, now, end_ms).unwrap()).unwrap()
        }
    }

    /// A round boot time, so the buckets of every range start on it.
    const T: u64 = 3_600_000_000;

    fn cpu(cpu: f32) -> Sample {
        Sample {
            cpu,
            threads: vec![cpu, 0.0],
            gpu: None,
            temperatures: vec![("Processor".into(), 40.0 + cpu)],
            ..Sample::default()
        }
    }

    fn record(recorder: &mut Recorder, from_s: u64, to_s: u64, every_s: u64, value: f32) {
        for s in (from_s..to_s).step_by(every_s as usize) {
            recorder.record(T + s * 1000, every_s * 1000, &cpu(value));
        }
    }

    #[test]
    fn the_reply_is_short_and_exactly_the_contract() {
        let mut r = Recorder::default();
        record(&mut r, 0, 30, 2, 36.25007);
        r.record_apps(T, vec![app(7, 1.234_567_8, 1_234_567_890.0)]);
        let text = r.json(Range::Hour, T + 28_000, 5).unwrap();
        assert!(text.contains("36.25,") || text.contains("36.25]"), "{text}");
        assert!(
            text.contains("1.235e9") && !text.contains("36.2500"),
            "{text}"
        );
        // Times stay whole numbers, which a reader of `u64` insists on.
        assert!(text.contains("\"end_ms\":5,") || text.contains("\"end_ms\":0,"));
        let read: History = serde_json::from_str(&text).unwrap();
        // Nothing is lost on the way through the contract's own type.
        let again = serde_json::to_string(&read).unwrap();
        assert_eq!(serde_json::from_str::<History>(&again).unwrap(), read);
        assert_eq!(read.cpu.iter().flatten().count(), 1);
        assert_eq!(read.apps[0].id, ProcId { pid: 7, start: 1 });
    }

    /// The last `n` points.
    fn tail(series: &Series, n: usize) -> Vec<Option<f32>> {
        assert_eq!(series.len(), HISTORY_POINTS);
        series[HISTORY_POINTS - n..].to_vec()
    }

    #[test]
    fn values_keep_their_size_in_16_bits() {
        for v in [0.0, 0.3, 37.5, 100.0, 1.5e9, 8.0e12] {
            let back = unpack(pack(Some(v))).unwrap();
            assert!((back - v).abs() <= v * 0.004, "{v} became {back}");
        }
        assert_eq!(unpack(pack(None)), None);
        assert_eq!(unpack(pack(Some(-1.0))), Some(0.0));
    }

    #[test]
    fn each_range_averages_its_own_buckets() {
        let mut r = Recorder::default();
        // A minute at 10 %, then a minute at 30 %.
        record(&mut r, 0, 60, 2, 10.0);
        record(&mut r, 60, 120, 2, 30.0);
        let now = T + 118_000;
        let five = r.read(Range::FiveMinutes, now, 1_000_000_000_000);
        assert_eq!(five.end_ms, 1_000_000_000_000);
        // 2.5 s buckets: 48 of them, and nothing before the start.
        let measured = five.cpu.iter().flatten().count();
        assert_eq!(measured, 48);
        assert_eq!(tail(&five.cpu, 2), [Some(30.0), Some(30.0)]);
        assert_eq!(five.cpu[HISTORY_POINTS - 49], None);
        // 30 s buckets.
        let hour = r.read(Range::Hour, now, 0);
        assert_eq!(
            tail(&hour.cpu, 4),
            [Some(10.0), Some(10.0), Some(30.0), Some(30.0)]
        );
        assert_eq!(hour.cpu.iter().flatten().count(), 4);
        // One 6 minute bucket, holding both halves.
        let day = r.read(Range::TwelveHours, now, 0);
        assert_eq!(tail(&day.cpu, 2), [None, Some(20.0)]);
        assert_eq!(tail(&day.threads[0], 1), [Some(20.0)]);
        assert_eq!(tail(&day.threads[1], 1), [Some(0.0)]);
        assert_eq!(day.temperatures[0].label, "Processor");
        assert_eq!(tail(&day.temperatures[0].values, 1), [Some(60.0)]);
        assert_eq!(tail(&day.gpu, 1), [None]);
    }

    #[test]
    fn a_computer_just_started_has_every_point_too() {
        let mut r = Recorder::default();
        // Four minutes after boot there are fewer buckets than points, in every range.
        for s in (200..240).step_by(2) {
            r.record(s * 1000, 2000, &cpu(10.0));
        }
        for (range, measured) in Range::ALL.into_iter().zip([16, 2, 1]) {
            let read = r.read(range, 238_000, 0);
            assert!(tail(&read.cpu, measured).iter().all(|p| *p == Some(10.0)));
            assert_eq!(read.cpu.iter().flatten().count(), measured);
            assert_eq!(read.threads[0].len(), HISTORY_POINTS);
        }
    }

    #[test]
    fn a_slow_refresh_leaves_no_holes() {
        let mut r = Recorder::default();
        // Every 10 s, four buckets apart in the 5 minute range.
        record(&mut r, 0, 100, 10, 5.0);
        let five = r.read(Range::FiveMinutes, T + 90_000, 0);
        assert_eq!(five.cpu.iter().flatten().count(), 37);
        assert!(tail(&five.cpu, 37).iter().all(|p| *p == Some(5.0)));
    }

    #[test]
    fn sleep_shows_as_a_gap() {
        let mut r = Recorder::default();
        record(&mut r, 0, 60, 2, 10.0);
        // Asleep from 58 s to 150 s of the boot clock.
        record(&mut r, 150, 180, 2, 20.0);
        let five = r.read(Range::FiveMinutes, T + 178_000, 0);
        let at = |second: u64| five.cpu[HISTORY_POINTS - 1 - (178 - second) as usize * 2 / 5];
        assert_eq!(at(50), Some(10.0));
        assert_eq!(at(100), None);
        assert_eq!(at(140), None);
        assert_eq!(at(160), Some(20.0));
    }

    #[test]
    fn a_sleep_longer_than_a_range_empties_it() {
        let mut r = Recorder::default();
        record(&mut r, 0, 300, 2, 10.0);
        record(&mut r, 100_000, 100_006, 2, 20.0);
        let five = r.read(Range::FiveMinutes, T + 100_004_000, 0);
        assert_eq!(five.cpu.iter().flatten().count(), 2);
        assert_eq!(tail(&five.cpu, 2), [Some(20.0), Some(20.0)]);
    }

    fn app(pid: u32, cpu: f32, memory: f32) -> AppSample {
        AppSample {
            id: ProcId { pid, start: 1 },
            name: format!("app{pid}"),
            values: [cpu, memory, 0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn apps_are_recorded_and_held_between_scans() {
        let mut r = Recorder::default();
        assert!(r.apps_due(T));
        record(&mut r, 0, 30, 2, 1.0);
        r.record_apps(T, vec![app(1, 5.0, 100.0)]);
        assert!(!r.apps_due(T + 59_000));
        assert!(r.apps_due(T + 60_000));
        // The machine has moved on; the app was last scanned 28 s ago and still runs.
        let five = r.read(Range::FiveMinutes, T + 28_000, 0);
        assert_eq!(five.apps.len(), 1);
        assert_eq!(five.apps[0].name, "app1");
        assert_eq!(tail(&five.apps[0].cpu, 3), [Some(5.0); 3]);
        assert_eq!(five.apps[0].cpu[0], None);
        assert_eq!(tail(&five.apps[0].disk, 1), [Some(0.0)]);
    }

    #[test]
    fn an_ended_app_stays_only_if_it_was_among_the_biggest() {
        let mut r = Recorder::default();
        let small = |from: u32| (from..from + 20).map(|pid| app(pid, 1.0, 10.0));
        let mut all: Vec<_> = small(1).collect();
        all.push(app(100, 90.0, 10.0));
        all.push(app(101, 0.0, 1.0));
        r.record(T, 2000, &cpu(1.0));
        r.record_apps(T, all);
        r.record(T + 30_000, 30_000, &cpu(1.0));
        r.record_apps(T + 30_000, small(1).collect());
        let hour = r.read(Range::Hour, T + 30_000, 0);
        let ids: Vec<u32> = hour.apps.iter().map(|a| a.id.pid).collect();
        assert!(ids.contains(&100), "used the most CPU: {ids:?}");
        assert!(!ids.contains(&101), "was small: {ids:?}");
        assert_eq!(ids.len(), 21);
        let gone = hour.apps.iter().find(|a| a.id.pid == 100).unwrap();
        assert_eq!(tail(&gone.cpu, 2), [Some(90.0), None]);
    }

    #[test]
    fn no_more_than_the_cap_of_apps_is_kept() {
        let mut r = Recorder::default();
        r.record_apps(T, (1..=400).map(|i| app(i, 0.0, i as f32)).collect());
        assert_eq!(r.apps.len(), APPS);
        // The smallest were left out.
        assert!(r.apps.keys().all(|id| id.pid > 400 - APPS as u32));
    }
}
