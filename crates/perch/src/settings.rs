//! Preferences logic: who holds the newest config, the preset choices and the bar preview.
use crate::format;
use perch_proto::*;

/// Keeps one `SetConfig` in flight so an older echo can never undo a newer edit.
#[derive(Debug, Default)]
pub struct ConfigSync {
    current: Option<Config>,
    in_flight: bool,
    dirty: bool,
}

#[derive(Debug, PartialEq)]
pub enum Next {
    Send(Box<Config>),
    /// Everything is sent; ask the daemon what it kept.
    Reload,
}

impl ConfigSync {
    /// `None` until the daemon has answered once; nothing can be edited before that.
    pub fn current(&self) -> Option<&Config> {
        self.current.as_ref()
    }

    /// Applies `change` to the newest config. Returns what to send now, if anything.
    pub fn edit(&mut self, change: impl FnOnce(&mut Config)) -> Option<Config> {
        let config = self.current.as_mut()?;
        let before = config.clone();
        change(config);
        if *config == before {
            return None;
        }
        if self.in_flight {
            self.dirty = true;
            return None;
        }
        self.in_flight = true;
        Some(config.clone())
    }

    pub fn sent(&mut self) -> Next {
        match &self.current {
            Some(config) if self.dirty => {
                self.dirty = false;
                Next::Send(Box::new(config.clone()))
            }
            _ => {
                self.in_flight = false;
                Next::Reload
            }
        }
    }

    /// Takes the daemon's copy. Returns whether it replaced ours.
    pub fn remote(&mut self, config: Config) -> bool {
        if self.in_flight || self.current.as_ref() == Some(&config) {
            return false;
        }
        self.current = Some(config);
        true
    }
}

/// Preset values for a drop-down, with the current one added if it is not a preset,
/// so that opening Preferences never rewrites a hand-edited value.
pub fn choices<T: PartialOrd + Copy>(presets: &[T], current: T) -> (Vec<T>, usize) {
    let mut all = presets.to_vec();
    if !all.contains(&current) {
        all.push(current);
        all.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    }
    let selected = all.iter().position(|v| *v == current).unwrap_or(0);
    (all, selected)
}

pub const AGE_HOURS: [u32; 6] = [1, 6, 12, 24, 48, 168];
pub const IDLE_CPU: [f64; 4] = [0.5, 1.0, 2.0, 5.0];
pub const REFRESH_SECS: [u32; 3] = [1, 2, 5];
pub const ACCENTS: [(&str, &str); 5] = [
    ("#3584e4", "Blue"),
    ("#2190a4", "Teal"),
    ("#ed5b00", "Orange"),
    ("#9141ac", "Purple"),
    ("#6f8396", "Slate"),
];

pub fn age_label(hours: u32) -> String {
    match hours {
        1 => "1 hour".to_string(),
        h if h % 24 != 0 => format!("{h} hours"),
        24 => "1 day".to_string(),
        h => format!("{} days", h / 24),
    }
}

/// Keeps amber at or below red after either handle moves.
pub fn ordered(limit: Limit, moved_amber: bool) -> Limit {
    match limit {
        Limit { amber, red } if amber <= red => limit,
        Limit { amber, .. } if moved_amber => Limit { amber, red: amber },
        Limit { red, .. } => Limit { amber: red, red },
    }
}

/// How CPU, RAM, swap and disk can draw their value.
pub const ITEM_STYLES: [(ItemStyle, &str); 5] = [
    (ItemStyle::Label, "Number"),
    (ItemStyle::RingPercent, "Ring + %"),
    (ItemStyle::Ring, "Ring only"),
    (ItemStyle::Bar, "Icon + bar"),
    (ItemStyle::Graph, "Mini graph"),
];

pub fn has_style(kind: BarKind) -> bool {
    matches!(
        kind,
        BarKind::Cpu | BarKind::Ram | BarKind::Swap | BarKind::Disk
    )
}

pub fn item_title(kind: BarKind) -> &'static str {
    match kind {
        BarKind::Cpu => "CPU",
        BarKind::Ram => "Memory",
        BarKind::Swap => "Swap",
        BarKind::Disk => "Disk",
        BarKind::Network => "Network speed",
        BarKind::Ring => "Internet health ring",
        BarKind::Temperature => "Temperature",
        BarKind::Battery => "Battery",
    }
}

/// Whether the bar is plain numbers: no words, icons, meters or arrows.
pub fn numbers_only(config: &Config) -> bool {
    let plain = |i: &BarItem| !i.icon && !i.name && i.style == ItemStyle::Label;
    config.bar.items.iter().all(plain)
}

/// Off goes back to words and arrows.
pub fn set_numbers_only(config: &mut Config, on: bool) {
    for item in &mut config.bar.items {
        let usual = BarItem::new(item.kind, item.shown);
        item.icon = !on && usual.icon;
        item.name = !on && usual.name;
        if on {
            item.style = ItemStyle::Label;
        }
    }
}

/// How long Keep awake can be asked for; `None` is until turned off.
pub const AWAKE_FOR: [(Option<u32>, &str); 4] = [
    (Some(30), "30 min"),
    (Some(60), "1 hour"),
    (Some(120), "2 hours"),
    (None, "Until I turn it off"),
];

/// The choice to light for what the daemon says: 0 is off, then `AWAKE_FOR`. A timed one is
/// only known to be `picked` while what is left fits it.
pub fn awake_choice(awake: Option<Awake>, picked: Option<u32>, now: u64) -> Option<usize> {
    let Some(awake) = awake else { return Some(0) };
    let at = |minutes| AWAKE_FOR.iter().position(|(m, _)| *m == minutes);
    match awake.until {
        None => at(None),
        Some(until) => picked
            .filter(|&picked| minutes_left(until, now) <= picked + 1)
            .and_then(|picked| at(Some(picked))),
    }
    .map(|i| i + 1)
}

/// Whole minutes left of a timed request, to send it again with another choice.
pub fn minutes_left(until: u64, now: u64) -> u32 {
    (until.saturating_sub(now).div_ceil(60).max(1)) as u32
}

/// Moves the item at `from` so that it ends up at `to`.
pub fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from < items.len() && to < items.len() && from != to {
        let item = items.remove(from);
        items.insert(to, item);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Nothing to judge: the probe is off or has not finished.
    Unknown,
    Normal,
    Amber,
    Red,
}

pub fn level(value: f64, limit: Limit) -> Level {
    if value >= limit.red {
        Level::Red
    } else if value >= limit.amber {
        Level::Amber
    } else {
        Level::Normal
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Segment {
    Metric {
        label: Option<&'static str>,
        icon: bool,
        kind: BarKind,
        style: ItemStyle,
        /// 0..=100.
        value: f64,
        level: Level,
    },
    Network {
        down: String,
        up: String,
        two_lines: bool,
        arrows: bool,
    },
    Ring {
        /// 0..=1 of the circle.
        fill: f64,
        level: Level,
    },
    /// Temperature and battery: text only.
    Reading {
        label: Option<&'static str>,
        icon: bool,
        kind: BarKind,
        text: String,
    },
}

fn pct(part: u64, whole: u64) -> f64 {
    format::ratio(part, whole) * 100.0
}

fn ring(config: &Config, totals: &Totals) -> Segment {
    let health = &totals.health;
    let grade = match health.grade {
        _ if !config.probe.enabled => Level::Unknown,
        HealthGrade::Poor => Level::Red,
        HealthGrade::Fair => Level::Amber,
        HealthGrade::Good => Level::Normal,
        HealthGrade::Unknown => Level::Unknown,
    };
    let (fill, level) = match config.ring {
        RingShows::Health => (1.0, grade),
        RingShows::Latency => {
            let limit = config.limits.latency_ms;
            let ms = health.latency_ms.unwrap_or(0.0);
            ((ms / limit.red.max(1.0)).clamp(0.0, 1.0), level(ms, limit))
        }
        // Full at 10 MB/s: the contract carries no link speed.
        RingShows::Bandwidth => (
            ((totals.net_down + totals.net_up) / 10e6).clamp(0.0, 1.0),
            Level::Normal,
        ),
        RingShows::Wifi => {
            let signal = health
                .wifi
                .as_ref()
                .map_or(0.0, |w| f64::from(w.signal_pct));
            (signal / 100.0, Level::Normal)
        }
    };
    Segment::Ring { fill, level }
}

/// The top bar as the current settings would draw it, left to right within each position.
pub fn preview(config: &Config, totals: &Totals) -> Vec<(Position, Segment)> {
    let limits = &config.limits;
    let shown = config.bar.items.iter().filter(|i| i.shown);
    shown
        .filter_map(|item| {
            let metric = |label: &'static str, value: f64, limit: Limit| Segment::Metric {
                label: item.name.then_some(label),
                icon: item.icon,
                kind: item.kind,
                style: item.style,
                value,
                level: level(value, limit),
            };
            let reading = |label: &'static str, text: String| Segment::Reading {
                label: item.name.then_some(label),
                icon: item.icon,
                kind: item.kind,
                text,
            };
            let segment = match item.kind {
                BarKind::Cpu => metric("CPU", totals.cpu.used, limits.cpu),
                BarKind::Ram => metric("RAM", pct(totals.mem_used, totals.mem_total), limits.ram),
                BarKind::Swap => {
                    let used = pct(totals.swap_used, totals.swap_total);
                    if used < config.bar.swap_above {
                        return None;
                    }
                    metric("SWAP", used, limits.swap)
                }
                BarKind::Disk => metric(
                    "DISK",
                    pct(totals.disk_used, totals.disk_total),
                    limits.disk,
                ),
                BarKind::Network => {
                    let text = |v| format::rate(v, config.network.unit, config.network.decimals);
                    Segment::Network {
                        down: text(totals.net_down),
                        up: text(totals.net_up),
                        two_lines: config.network.two_lines,
                        arrows: item.icon,
                    }
                }
                BarKind::Ring => ring(config, totals),
                BarKind::Temperature => reading("TEMP", format!("{:.0}°", totals.temp_c?)),
                BarKind::Battery => reading("BAT", format!("{:.0}%", totals.battery?.charge_pct)),
            };
            Some((item.position, segment))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    fn loaded() -> ConfigSync {
        let mut sync = ConfigSync::default();
        assert!(sync.remote(Config::default()));
        sync
    }

    #[test]
    fn edits_wait_for_the_send_in_flight_and_keep_the_newest_value() {
        let mut sync = loaded();
        assert_eq!(sync.edit(|c| c.refresh_secs = 5).unwrap().refresh_secs, 5);
        assert_eq!(sync.edit(|c| c.compact = true), None);
        assert!(!sync.remote(Config {
            refresh_secs: 5,
            ..Config::default()
        }));
        let Next::Send(second) = sync.sent() else {
            panic!()
        };
        assert!(second.compact && second.refresh_secs == 5);
        assert_eq!(sync.sent(), Next::Reload);
        assert!(sync.remote(Config::default()));
    }

    #[test]
    fn nothing_is_sent_before_loading_or_without_a_change() {
        assert_eq!(ConfigSync::default().edit(|c| c.compact = true), None);
        assert_eq!(loaded().edit(|c| c.compact = false), None);
    }

    #[test]
    fn an_edit_leaves_other_fields_alone() {
        let mut sync = ConfigSync::default();
        sync.remote(Config {
            refresh_secs: 10,
            protected: vec!["db".into()],
            ..Config::default()
        });
        let sent = sync.edit(|c| c.compact = true).unwrap();
        assert_eq!((sent.refresh_secs, sent.protected.len()), (10, 1));
    }

    #[test]
    fn a_hand_edited_value_joins_the_presets() {
        assert_eq!(
            choices(&AGE_HOURS, 36),
            (vec![1, 6, 12, 24, 36, 48, 168], 4)
        );
        assert_eq!(choices(&AGE_HOURS, 24).1, 3);
        assert_eq!(age_label(36), "36 hours");
        assert_eq!(age_label(48), "2 days");
    }

    #[test]
    fn amber_never_passes_red() {
        let l = Limit {
            amber: 90.0,
            red: 80.0,
        };
        assert_eq!(
            ordered(l, true),
            Limit {
                amber: 90.0,
                red: 90.0
            }
        );
        assert_eq!(
            ordered(l, false),
            Limit {
                amber: 80.0,
                red: 80.0
            }
        );
    }

    #[test]
    fn numbers_only_drops_every_word_and_arrow_and_comes_back() {
        let mut c = Config::default();
        assert!(!numbers_only(&c));
        set_numbers_only(&mut c, true);
        assert!(numbers_only(&c));
        for (_, segment) in preview(&c, &fixtures::totals()) {
            match segment {
                Segment::Metric { label, icon, .. } => assert_eq!((label, icon), (None, false)),
                Segment::Network { arrows, .. } => assert!(!arrows),
                Segment::Reading { label, icon, .. } => assert_eq!((label, icon), (None, false)),
                Segment::Ring { .. } => {}
            }
        }
        set_numbers_only(&mut c, false);
        assert_eq!(c, Config::default());
    }

    #[test]
    fn one_item_with_a_meter_is_not_numbers_only_and_keeps_it() {
        let mut c = Config::default();
        set_numbers_only(&mut c, true);
        c.bar.items[0].style = ItemStyle::Bar;
        assert!(!numbers_only(&c));
        set_numbers_only(&mut c, false);
        assert_eq!(c.bar.items[0].style, ItemStyle::Bar);
        assert!(c.bar.items[0].name);
    }

    #[test]
    fn the_ring_is_not_green_without_a_probe() {
        let mut config = Config::default();
        config.probe.enabled = false;
        let ring = ring(&config, &fixtures::totals());
        assert_eq!(
            ring,
            Segment::Ring {
                fill: 1.0,
                level: Level::Unknown
            }
        );
    }

    #[test]
    fn preview_hides_swap_under_its_threshold_and_follows_order() {
        let mut c = Config::default();
        let kinds = |c: &Config| preview(c, &fixtures::totals()).len();
        assert_eq!(kinds(&c), 4);
        c.bar.swap_above = 10.0;
        assert_eq!(kinds(&c), 5);
        move_item(&mut c.bar.items, 5, 0);
        assert!(matches!(
            preview(&c, &fixtures::totals())[0].1,
            Segment::Network { .. }
        ));
    }

    #[test]
    fn preview_places_each_item_and_shows_readings_the_machine_has() {
        let mut c = Config::default();
        c.bar.items.iter_mut().for_each(|i| i.shown = false);
        for item in c.bar.items.iter_mut() {
            if matches!(
                item.kind,
                BarKind::Cpu | BarKind::Temperature | BarKind::Battery
            ) {
                item.shown = true;
            }
        }
        c.bar.items[0].position = Position::Left;
        let mut totals = fixtures::totals();
        totals.temp_c = Some(52.6);
        totals.battery = None;
        let placed = preview(&c, &totals);
        assert_eq!(placed.len(), 2);
        assert_eq!(placed[0].0, Position::Left);
        assert!(
            matches!(&placed[1], (Position::Right, Segment::Reading { text, .. }) if text == "53°")
        );
    }

    #[test]
    fn keep_awake_resends_what_is_left() {
        assert_eq!(minutes_left(1_000 + 90 * 60, 1_000), 90);
        assert_eq!(minutes_left(1_061, 1_000), 2);
        assert_eq!(minutes_left(900, 1_000), 1);
    }

    #[test]
    fn keep_awake_lights_what_was_picked_while_it_fits() {
        let until = |until| {
            Some(Awake {
                until,
                screen: true,
            })
        };
        assert_eq!(awake_choice(None, Some(30), 0), Some(0));
        assert_eq!(awake_choice(until(None), None, 0), Some(4));
        assert_eq!(awake_choice(until(Some(1800)), Some(30), 0), Some(1));
        assert_eq!(awake_choice(until(Some(7200)), Some(30), 0), None);
        assert_eq!(awake_choice(until(Some(1800)), None, 0), None);
    }
}
