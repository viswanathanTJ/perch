//! Processor power from the energy counters in `/sys/class/powercap`, which AMD's
//! processors fill in too.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Over longer than this a counter could have gone round more than once.
const LONGEST: Duration = Duration::from_secs(600);
const SHORTEST: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Counter {
    microjoules: u64,
    /// The value it starts over at.
    range: u64,
}

fn number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// The processor packages. Their parts and the `mmio` view of the same counters are not
/// added a second time.
fn packages(class: &Path) -> HashMap<String, Counter> {
    let entries = std::fs::read_dir(class).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let zone = entry.file_name().into_string().ok()?;
            let number_of = zone.strip_prefix("intel-rapl:")?;
            number_of.parse::<u32>().ok()?;
            let dir = entry.path();
            let name = std::fs::read_to_string(dir.join("name")).ok()?;
            name.starts_with("package-").then_some(())?;
            let counter = Counter {
                microjoules: number(&dir.join("energy_uj"))?,
                range: number(&dir.join("max_energy_range_uj"))?,
            };
            Some((zone, counter))
        })
        .collect()
}

/// Energy used between two readings of a counter that wraps around.
fn used(then: Counter, now: Counter) -> Option<u64> {
    if now.microjoules >= then.microjoules {
        Some(now.microjoules - then.microjoules)
    } else {
        then.range
            .checked_sub(then.microjoules)?
            .checked_add(now.microjoules)
    }
}

/// Watts over `elapsed`, added up over the packages read both times.
fn power(
    then: &HashMap<String, Counter>,
    now: &HashMap<String, Counter>,
    elapsed: Duration,
) -> Option<f64> {
    if !(SHORTEST..=LONGEST).contains(&elapsed) {
        return None;
    }
    let spent: Vec<u64> = now
        .iter()
        .filter_map(|(zone, &now)| used(*then.get(zone)?, now))
        .collect();
    let watts = spent.iter().sum::<u64>() as f64 / 1e6 / elapsed.as_secs_f64();
    (!spent.is_empty() && watts < 2000.0).then_some(watts)
}

#[derive(Default)]
pub struct Meter {
    last: Option<(Instant, HashMap<String, Counter>)>,
}

impl Meter {
    /// The average since the previous call; `None` on the first.
    pub fn watts(&mut self, class: &Path) -> Option<f64> {
        let now = (Instant::now(), packages(class));
        let watts = self
            .last
            .as_ref()
            .and_then(|(at, then)| power(then, &now.1, now.0.duration_since(*at)));
        self.last = Some(now);
        watts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zones(microjoules: &[(&str, u64)]) -> HashMap<String, Counter> {
        microjoules
            .iter()
            .map(|&(zone, microjoules)| {
                let range = 1_000_000_000;
                (zone.to_owned(), Counter { microjoules, range })
            })
            .collect()
    }

    #[test]
    fn watts_survive_a_counter_going_round() {
        let two = Duration::from_secs(2);
        let then = zones(&[("a", 999_000_000), ("b", 5_000_000)]);
        let now = zones(&[("a", 9_000_000), ("b", 25_000_000), ("new", 7)]);
        // 10 J across the wrap and 20 J plain, over 2 s.
        assert_eq!(power(&then, &now, two), Some(15.0));
        assert_eq!(power(&then, &now, Duration::from_secs(3600)), None);
        assert_eq!(power(&then, &now, Duration::ZERO), None);
        assert_eq!(power(&HashMap::new(), &now, two), None);
        // A range smaller than the value that was read is nonsense.
        let odd = Counter {
            microjoules: 10,
            range: 5,
        };
        assert_eq!(
            used(
                odd,
                Counter {
                    microjoules: 1,
                    range: 5
                }
            ),
            None
        );
    }

    #[test]
    fn only_packages_are_read_and_the_first_reading_has_no_watts() {
        let root = std::env::temp_dir().join(format!("perch-rapl-{}", std::process::id()));
        let zone = |dir: &str, name: &str, energy: &str| {
            let dir = root.join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("name"), name).unwrap();
            std::fs::write(dir.join("energy_uj"), energy).unwrap();
            std::fs::write(dir.join("max_energy_range_uj"), "262143328850\n").unwrap();
        };
        zone("intel-rapl:0", "package-0\n", "100\n");
        zone("intel-rapl:0:0", "core\n", "100\n");
        zone("intel-rapl:1", "psys\n", "100\n");
        zone("intel-rapl-mmio:0", "package-0\n", "100\n");
        assert_eq!(packages(&root).keys().collect::<Vec<_>>(), ["intel-rapl:0"]);
        let mut meter = Meter::default();
        assert_eq!(meter.watts(&root), None);
        std::thread::sleep(SHORTEST);
        zone("intel-rapl:0", "package-0\n", "1000100\n");
        assert!(meter.watts(&root).is_some_and(|w| w > 0.0 && w <= 20.0));
        // Without the right to read them there is no figure, and no failure.
        assert_eq!(Meter::default().watts(Path::new("/nonexistent")), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}
