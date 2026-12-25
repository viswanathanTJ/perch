//! Text for numbers. Sizes use 1024 steps and rates 1000 steps, matching the fixtures.
use perch_proto::RateUnit;

const DASH: &str = "—";

/// How rates are written, from the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Units {
    pub rate: RateUnit,
    pub decimals: u8,
}

impl Default for Units {
    fn default() -> Units {
        let network = perch_proto::NetworkConfig::default();
        Units {
            rate: network.unit,
            decimals: network.decimals,
        }
    }
}

pub fn dash() -> String {
    DASH.to_string()
}

/// `0 B`, `480 MB`, `3.7 GB`.
pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut scaled = value as f64;
    let mut unit = 0;
    while scaled >= 1023.5 && unit < UNITS.len() - 1 {
        scaled /= 1024.0;
        unit += 1;
    }
    let decimals = if unit >= 3 && scaled < 99.95 { 1 } else { 0 };
    format!("{scaled:.decimals$} {}", UNITS[unit])
}

/// `1.5 K/s`, `310 K/s`, `2.1 M/s`. Values of 100 and up drop their decimals.
pub fn rate(bytes_per_sec: f64, unit: RateUnit, decimals: u8) -> String {
    let mut value = bytes_per_sec.max(0.0) / 1000.0;
    if unit == RateUnit::Bits {
        value *= 8.0;
    }
    let mut step = 0;
    while value >= 999.5 && step < 2 {
        value /= 1000.0;
        step += 1;
    }
    let decimals = if value >= 99.95 {
        0
    } else {
        usize::from(decimals)
    };
    let prefix = ["K", "M", "G"][step];
    let suffix = match unit {
        RateUnit::Short => "/s",
        RateUnit::Bytes => "B/s",
        RateUnit::Bits => "b/s",
    };
    format!("{value:.decimals$} {prefix}{suffix}")
}

/// A table cell: a quiet `0` keeps idle rows easy to skip.
pub fn rate_cell(bytes_per_sec: f64, unit: RateUnit, decimals: u8) -> String {
    if bytes_per_sec < 1.0 {
        "0".to_string()
    } else {
        rate(bytes_per_sec, unit, decimals)
    }
}

/// The two largest units: `40 s`, `5 min`, `3 h 5 min`, `2 d 6 h`.
pub fn duration(seconds: u64) -> String {
    let (d, h, m) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (d, h, m) {
        (0, 0, 0) => format!("{seconds} s"),
        (0, 0, m) => format!("{m} min"),
        (0, h, 0) => format!("{h} h"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, 0, _) => format!("{d} d"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

/// Replaces the home folder with `~`.
pub fn folder(path: &str, home: &str) -> String {
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => path.to_string(),
    }
}

pub fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0)
    }
}

pub fn processes(n: usize) -> String {
    if n == 1 {
        "1 process".to_string()
    } else {
        format!("{n} processes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_step_by_1024() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1024), "1 KB");
        assert_eq!(bytes(480 << 20), "480 MB");
        assert_eq!(bytes((37 << 30) / 10), "3.7 GB");
        assert_eq!(bytes(466 << 30), "466 GB");
    }

    #[test]
    fn rates_follow_the_configured_unit_and_decimals() {
        assert_eq!(rate(1500.0, RateUnit::Short, 1), "1.5 K/s");
        assert_eq!(rate(310e3, RateUnit::Short, 1), "310 K/s");
        assert_eq!(rate(2.1e6, RateUnit::Short, 1), "2.1 M/s");
        assert_eq!(rate(2.1e6, RateUnit::Bytes, 2), "2.10 MB/s");
        assert_eq!(rate(1500.0, RateUnit::Bits, 0), "12 Kb/s");
        assert_eq!(rate(999_900.0, RateUnit::Short, 1), "1.0 M/s");
        assert_eq!(rate_cell(0.2, RateUnit::Short, 1), "0");
    }

    #[test]
    fn times_read_like_the_mockups() {
        assert_eq!(duration(40), "40 s");
        assert_eq!(duration(172_800), "2 d");
        assert_eq!(duration(194_400), "2 d 6 h");
        assert_eq!(duration(3900), "1 h 5 min");
    }

    #[test]
    fn home_is_shortened_only_on_a_path_boundary() {
        assert_eq!(folder("/home/sam/shop", "/home/sam"), "~/shop");
        assert_eq!(folder("/home/sam", "/home/sam"), "~");
        assert_eq!(folder("/home/samantha", "/home/sam"), "/home/samantha");
    }
}
