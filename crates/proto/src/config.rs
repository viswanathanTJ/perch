use serde::{Deserialize, Serialize};

/// `~/.config/perch/config.toml`. A missing key takes its default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Seconds between top-bar refreshes, 1..=60.
    pub refresh_secs: u32,
    pub start_at_login: bool,
    pub compact: bool,
    pub theme: Theme,
    pub background: Background,
    /// How strongly the window's cards stand out from the background, 0..=100.
    pub glass: u8,
    pub confirm_stop: bool,
    /// `#rrggbb`.
    pub accent: String,
    pub bar: BarConfig,
    /// The Overview page, in order.
    pub overview: Vec<Card>,
    /// Columns left out of the Apps table.
    pub hidden_columns: Vec<AppColumn>,
    pub network: NetworkConfig,
    pub ring: RingShows,
    pub limits: Limits,
    pub idle: IdleConfig,
    pub probe: ProbeConfig,
    /// Extra app names that can never be stopped, on top of the built-in list.
    pub protected: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            refresh_secs: 2,
            start_at_login: true,
            compact: false,
            theme: Theme::System,
            background: Background::Dusk,
            glass: 60,
            confirm_stop: true,
            accent: "#3584e4".into(),
            bar: BarConfig::default(),
            overview: Card::defaults(),
            hidden_columns: vec![AppColumn::Gpu, AppColumn::Port],
            network: NetworkConfig::default(),
            ring: RingShows::Health,
            limits: Limits::default(),
            idle: IdleConfig::default(),
            probe: ProbeConfig::default(),
            protected: Vec::new(),
        }
    }
}

impl Config {
    /// Pulls hand-edited values back into range.
    pub fn sanitized(mut self) -> Self {
        self.refresh_secs = self.refresh_secs.clamp(1, 60);
        self.network.decimals = self.network.decimals.min(2);
        self.bar.top_apps = self.bar.top_apps.clamp(1, 20);
        self.idle.max_cpu = self.idle.max_cpu.clamp(0.1, 100.0);
        self.idle.min_age_hours = self.idle.min_age_hours.clamp(1, 24 * 30);
        self.probe.interval_secs = self.probe.interval_secs.clamp(2, 600);
        let hex = self.accent.strip_prefix('#').unwrap_or("");
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.accent = Config::default().accent;
        }
        self.glass = self.glass.min(100);
        if std::mem::take(&mut self.bar.hide_labels) {
            self.bar.items.iter_mut().for_each(|i| i.name = false);
        }
        // Every kind is listed exactly once; one the file leaves out is hidden.
        let mut seen = Vec::new();
        let missing = BarConfig::default()
            .items
            .into_iter()
            .map(|i| BarItem { shown: false, ..i });
        self.bar.items.extend(missing);
        self.bar.items.retain(|i| {
            !seen.contains(&i.kind) && {
                seen.push(i.kind);
                true
            }
        });
        let mut cards = Vec::new();
        self.overview.retain_mut(|c| {
            c.width = c.width.clamp(1, 2);
            !cards.contains(&c.kind) && {
                cards.push(c.kind);
                true
            }
        });
        self
    }
}

/// For the window and the hover panels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// The colours the window paints behind its cards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    #[default]
    Dusk,
    Forest,
    Ember,
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardKind {
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Temperature,
    Battery,
    Apps,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub kind: CardKind,
    /// Columns out of two.
    #[serde(default = "one")]
    pub width: u8,
    /// The graph is split by app. Temperature, battery and apps ignore it.
    #[serde(default)]
    pub by_app: bool,
}

fn one() -> u8 {
    1
}

impl Card {
    pub fn new(kind: CardKind) -> Card {
        Card {
            kind,
            width: if kind == CardKind::Apps { 2 } else { 1 },
            by_app: false,
        }
    }

    pub fn defaults() -> Vec<Card> {
        use CardKind::*;
        [Cpu, Memory, Gpu, Disk, Network, Temperature]
            .map(Card::new)
            .to_vec()
    }
}

/// The columns that can be hidden. The name always shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppColumn {
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Status,
    Age,
    Port,
}

/// Which part of the top bar an item sits in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    Left,
    Center,
    #[default]
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarKind {
    Cpu,
    Ram,
    Swap,
    Disk,
    Network,
    Ring,
    Temperature,
    Battery,
}

/// How CPU, RAM, swap and disk draw their value. The word and the icon beside it are
/// `BarItem::name` and `BarItem::icon`.
/// The other kinds ignore it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ItemStyle {
    /// The number alone.
    #[default]
    Label,
    RingPercent,
    Ring,
    Bar,
    Graph,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "BarItemFile")]
pub struct BarItem {
    pub kind: BarKind,
    pub shown: bool,
    pub style: ItemStyle,
    /// For `Network`, the arrows. `Ring` has none.
    pub icon: bool,
    /// The word beside the number. `Network` and `Ring` have none.
    pub name: bool,
    pub position: Position,
}

impl BarItem {
    pub fn new(kind: BarKind, shown: bool) -> BarItem {
        use BarKind::*;
        BarItem {
            kind,
            shown,
            style: ItemStyle::Label,
            icon: matches!(kind, Network | Temperature | Battery),
            name: matches!(kind, Cpu | Ram | Swap | Disk),
            position: Position::Right,
        }
    }
}

/// As written in the file: 0.1 had no icon, name or position.
#[derive(Deserialize)]
struct BarItemFile {
    kind: BarKind,
    shown: bool,
    #[serde(default)]
    style: ItemStyle,
    icon: Option<bool>,
    name: Option<bool>,
    #[serde(default)]
    position: Position,
}

impl From<BarItemFile> for BarItem {
    fn from(file: BarItemFile) -> BarItem {
        let usual = BarItem::new(file.kind, file.shown);
        BarItem {
            style: file.style,
            icon: file.icon.unwrap_or(usual.icon),
            name: file.name.unwrap_or(usual.name),
            position: file.position,
            ..usual
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    /// Left to right within each position.
    pub items: Vec<BarItem>,
    /// From 0.1. `sanitized` turns it into `BarItem::name`.
    #[serde(skip_serializing)]
    pub hide_labels: bool,
    /// Swap stays hidden below this percentage.
    pub swap_above: f64,
    /// Rows in the hover panels that list apps, 1..=20.
    pub top_apps: u32,
}

impl Default for BarConfig {
    fn default() -> Self {
        let item = BarItem::new;
        BarConfig {
            items: vec![
                item(BarKind::Cpu, true),
                item(BarKind::Ram, true),
                item(BarKind::Swap, true),
                item(BarKind::Disk, false),
                item(BarKind::Ring, true),
                item(BarKind::Network, true),
                item(BarKind::Temperature, false),
                item(BarKind::Battery, false),
            ],
            hide_labels: false,
            swap_above: 50.0,
            top_apps: 8,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RateUnit {
    /// `1.5 K/s`
    Short,
    /// `1.5 KB/s`
    #[default]
    Bytes,
    /// `12 Kb/s`
    Bits,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub two_lines: bool,
    pub unit: RateUnit,
    pub decimals: u8,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        NetworkConfig {
            two_lines: true,
            unit: RateUnit::Bytes,
            decimals: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingShows {
    #[default]
    Health,
    Latency,
    Bandwidth,
    Wifi,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    pub amber: f64,
    pub red: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub cpu: Limit,
    pub ram: Limit,
    pub swap: Limit,
    pub disk: Limit,
    pub latency_ms: Limit,
}

impl Default for Limits {
    fn default() -> Self {
        let l = |amber, red| Limit { amber, red };
        Limits {
            cpu: l(80.0, 95.0),
            ram: l(80.0, 90.0),
            swap: l(50.0, 80.0),
            disk: l(85.0, 95.0),
            latency_ms: l(80.0, 200.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdleConfig {
    pub min_age_hours: u32,
    /// Percent of one core.
    pub max_cpu: f64,
    pub ignore: Vec<String>,
}

impl Default for IdleConfig {
    fn default() -> Self {
        let ignore = ["postgres", "dockerd", "syncthing", "adb"]
            .map(String::from)
            .to_vec();
        IdleConfig {
            min_age_hours: 24,
            max_cpu: 1.0,
            ignore,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProbeConfig {
    /// Turning this off stops all traffic Perch makes by itself.
    pub enabled: bool,
    /// `host:port`, timed with a TCP connect.
    pub target: String,
    pub dns_name: String,
    pub interval_secs: u32,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        ProbeConfig {
            enabled: true,
            target: "1.1.1.1:443".into(),
            dns_name: "one.one.one.one".into(),
            interval_secs: 10,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_config_is_the_default() {
        assert_eq!(
            serde_json::from_str::<Config>("{}").unwrap(),
            Config::default()
        );
    }

    #[test]
    fn a_file_from_0_1_keeps_its_look() {
        let old = r#"{"bar":{"hide_labels":true,"items":[
            {"kind":"network","shown":true,"style":"label"},
            {"kind":"cpu","shown":true,"style":"ring"}]}}"#;
        let c = serde_json::from_str::<Config>(old).unwrap().sanitized();
        let [network, cpu, rest @ ..] = &c.bar.items[..] else {
            panic!()
        };
        assert!(network.icon && network.position == Position::Right);
        assert!(!cpu.name && cpu.style == ItemStyle::Ring);
        assert!(rest.len() == 6 && rest.iter().all(|i| !i.shown));
        let again = serde_json::from_str::<Config>(&serde_json::to_string(&c).unwrap());
        assert_eq!(again.unwrap().sanitized(), c);
    }

    #[test]
    fn sanitized_repairs_bad_values() {
        let mut c = Config {
            refresh_secs: 0,
            accent: "red".into(),
            ..Config::default()
        };
        c.bar.items.push(c.bar.items[0].clone());
        let c = c.sanitized();
        assert_eq!(
            (c.refresh_secs, c.accent.as_str(), c.bar.items.len()),
            (1, "#3584e4", 8)
        );
    }
}
