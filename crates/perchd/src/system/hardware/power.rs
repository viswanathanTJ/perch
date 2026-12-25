//! Batteries, and the temperatures and fans of `hwmon`.

use super::{names, number, numbered, text};
use perch_proto::{Battery, BatteryState, Sensor, SensorKind};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Some firmware takes tens of milliseconds to answer. A chip that did is left alone
/// for a while, when the refresh asks.
const SLOW: Duration = Duration::from_millis(2);

/// The label of the processor's temperature.
pub const PROCESSOR: &str = "Processor";

fn battery(dir: &Path, name: String) -> Option<Battery> {
    let read = |file: &str| number::<f64>(dir.join(file));
    let word = |file: &str| text(dir.join(file)).filter(|v| v != "Unknown");
    let state = match text(dir.join("status")).as_deref() {
        Some("Charging") => BatteryState::Charging,
        Some("Discharging") => BatteryState::Discharging,
        Some("Full") => BatteryState::Full,
        Some("Not charging") => BatteryState::NotCharging,
        _ => BatteryState::Unknown,
    };
    // Drivers report energy in µWh, or charge in µAh and leave the volts to us.
    let energy = dir.join("energy_full").exists() || dir.join("energy_now").exists();
    let unit = if energy { "energy" } else { "charge" };
    let now = read(&format!("{unit}_now")).filter(|&v| v >= 0.0);
    let full = read(&format!("{unit}_full")).filter(|&v| v > 0.0);
    let design = read(&format!("{unit}_full_design")).filter(|&v| v > 0.0);

    let volts = read("voltage_now")
        .map(|v| v / 1e6)
        .filter(|v| (1.0..=100.0).contains(v));
    let nominal = read("voltage_min_design")
        .map(|v| v / 1e6)
        .filter(|v| (1.0..=100.0).contains(v))
        .or(volts);
    let watt_hours = |value: f64| {
        let wh = if energy {
            value / 1e6
        } else {
            value / 1e6 * nominal?
        };
        (0.5..=400.0).contains(&wh).then_some(wh)
    };
    // Some drivers give the current a sign for its direction.
    let current = read("current_now").map(f64::abs);
    let watts = read("power_now")
        .map(|p| p.abs() / 1e6)
        .or_else(|| Some(current? / 1e6 * volts?))
        .filter(|w| (0.01..=500.0).contains(w));
    // How fast `now` changes, per hour, in its own unit.
    let rate = if energy {
        watts.map(|w| w * 1e6)
    } else {
        current
            .filter(|&c| c > 0.0 && watts.is_some())
            .or_else(|| Some(watts? / volts? * 1e6))
    };

    let charge_pct = read("capacity")
        .filter(|p| (0.0..=100.0).contains(p))
        .or_else(|| Some((now? / full? * 100.0).min(100.0)))?;
    let held = now.or_else(|| Some(full? * charge_pct / 100.0));
    let to_go = match state {
        BatteryState::Discharging => held,
        BatteryState::Charging => full.zip(held).map(|(f, h)| f - h),
        _ => None,
    };
    let seconds_left = to_go
        .zip(rate)
        .map(|(left, per_hour)| left / per_hour * 3600.0)
        // A trickle of current would promise weeks.
        .filter(|s| (1.0..=360_000.0).contains(s))
        .map(|s| s as u64);

    Some(Battery {
        name,
        state,
        charge_pct,
        // A new pack may hold a little over its design; far over means a bad reading.
        health_pct: full
            .zip(design)
            .map(|(f, d)| f / d * 100.0)
            .filter(|h| *h <= 120.0),
        cycles: read("cycle_count")
            .filter(|c| (1.0..100_000.0).contains(c))
            .map(|c| c as u32),
        watts,
        seconds_left,
        full_wh: full.and_then(watt_hours),
        design_wh: design.and_then(watt_hours),
        volts,
        technology: word("technology"),
        maker: word("manufacturer"),
        model: word("model_name"),
        // In tenths of a degree; 0 is what a missing sensor reads.
        temp_c: read("temp")
            .map(|t| t / 10.0)
            .filter(|t| *t != 0.0 && (-20.0..100.0).contains(t)),
    })
}

/// The machine's own batteries, not those of mice or headsets.
pub fn batteries(class: &Path) -> Vec<Battery> {
    names(class)
        .into_iter()
        .filter_map(|name| {
            let dir = class.join(&name);
            let is = |file: &str, value: &str| text(dir.join(file)).as_deref() == Some(value);
            let ours = is("type", "Battery") && !is("scope", "Device") && !is("present", "0");
            ours.then(|| battery(&dir, name))?
        })
        .collect()
}

/// What to call a temperature, or `None` to leave it out. `raw` is the driver's label.
fn temperature_label(chip: &str, raw: &str, chip_has_tdie: bool) -> Option<String> {
    let fixed = |s: &str| Some(s.to_owned());
    match chip {
        // One per core would drown the rest; the package covers them.
        "coretemp" => raw.starts_with("Package").then(|| PROCESSOR.to_owned()),
        "k10temp" | "zenpower" => match raw {
            "Tdie" => fixed(PROCESSOR),
            "Tctl" => (!chip_has_tdie).then(|| PROCESSOR.to_owned()),
            _ => raw
                .strip_prefix("Tccd")
                .map(|die| format!("{PROCESSOR} die {die}")),
        },
        "cpu_thermal" => fixed(PROCESSOR),
        "amdgpu" => match raw {
            "junction" => fixed("Graphics hotspot"),
            "mem" => fixed("Graphics memory"),
            _ => fixed("Graphics"),
        },
        "nouveau" | "nvidia" | "i915" | "xe" => fixed("Graphics"),
        "nvme" => matches!(raw, "" | "Composite").then(|| "SSD".to_owned()),
        "drivetemp" => fixed("Disk"),
        "spd5118" | "jc42" => fixed("Memory module"),
        "acpitz" => fixed("Motherboard"),
        _ if chip.starts_with("pch_") => fixed("Chipset"),
        _ if ["iwlwifi", "mt7", "ath", "rtw"]
            .iter()
            .any(|p| chip.starts_with(p)) =>
        {
            fixed("Wi-Fi")
        }
        _ if chip.starts_with("BAT") => fixed("Battery"),
        // Embedded controllers, which name what each sensor sits beside.
        _ => match raw {
            "Other" | "Unknown" => None,
            "" => (!chip.starts_with("dell")).then(|| chip.to_owned()),
            "CPU" | "CPUTIN" => fixed("Processor area"),
            "GPU" => fixed("Graphics area"),
            "SODIMM" => fixed("Memory area"),
            "SYSTIN" => fixed("Motherboard"),
            _ if raw.starts_with("AUXTIN") => None,
            _ => fixed(raw),
        },
    }
}

fn fan_label(chip: &str, raw: &str) -> String {
    match raw {
        _ if chip == "amdgpu" || chip == "nouveau" => "Graphics fan".to_owned(),
        "" => "Fan".to_owned(),
        "CPU Fan" | "Processor Fan" => "Processor fan".to_owned(),
        "GPU Fan" | "Video Fan" => "Graphics fan".to_owned(),
        _ => raw.to_owned(),
    }
}

/// The order they are listed in.
fn rank(sensor: &Sensor) -> u8 {
    let starts = |p: &str| sensor.label.starts_with(p);
    match sensor.kind {
        _ if sensor.label == PROCESSOR => 0,
        SensorKind::Fan => 1,
        _ if starts(PROCESSOR) => 2,
        _ if starts("Graphics") => 3,
        _ if starts("Memory") => 4,
        _ if starts("SSD") || starts("Disk") => 5,
        _ if starts("Battery") => 7,
        _ => 6,
    }
}

/// Where a part slows down or shuts off: its critical temperature, else its highest.
fn limit(dir: &Path, input: &str) -> Option<f64> {
    ["_crit", "_max"].iter().find_map(|kind| {
        let file = dir.join(input.replace("_input", kind));
        // 0 and the like are what an unset register reads.
        number::<f64>(file)
            .map(|milli| milli / 1000.0)
            .filter(|v| *v > 0.0 && *v <= 150.0)
    })
}

/// What a sensor's file says now, unless that is nonsense.
fn reading(kind: SensorKind, file: &Path) -> Option<f64> {
    let value = number::<f64>(file)?;
    match kind {
        SensorKind::Temperature => Some(value / 1000.0).filter(|v| *v > 0.0 && *v < 125.0),
        // 0 is a fan standing still, which is worth showing.
        SensorKind::Fan => Some(value).filter(|v| (0.0..30_000.0).contains(v)),
    }
}

/// The temperatures and fans of one chip.
fn chip_sensors(chip: &str, dir: &Path) -> Vec<(Sensor, PathBuf)> {
    let files = names(dir);
    let label = |input: &str| {
        let label = input.replace("_input", "_label");
        text(dir.join(label)).unwrap_or_default()
    };
    let inputs = |prefix: &str| {
        let prefix = prefix.to_owned();
        files
            .iter()
            .filter(move |f| f.starts_with(&prefix) && f.ends_with("_input"))
    };
    let mut sensors = Vec::new();
    // Only AMD names a sensor two ways.
    let has_tdie =
        matches!(chip, "k10temp" | "zenpower") && inputs("temp").any(|i| label(i) == "Tdie");
    for input in inputs("temp") {
        let Some(name) = temperature_label(chip, &label(input), has_tdie) else {
            continue;
        };
        // Read after naming, as some sensors are slow to answer.
        let file = dir.join(input);
        if let Some(value) = reading(SensorKind::Temperature, &file) {
            let sensor = Sensor {
                label: name,
                kind: SensorKind::Temperature,
                value,
                limit: limit(dir, input),
            };
            sensors.push((sensor, file));
        }
    }
    for input in inputs("fan") {
        let file = dir.join(input);
        if let Some(value) = reading(SensorKind::Fan, &file) {
            let sensor = Sensor {
                label: fan_label(chip, &label(input)),
                kind: SensorKind::Fan,
                value,
                limit: None,
            };
            sensors.push((sensor, file));
        }
    }
    sensors
}

/// How long the list of sensors is good for.
const FOUND_FOR: Duration = Duration::from_secs(300);

fn is_processor(chip: &Path) -> bool {
    let name = text(chip.join("name")).unwrap_or_default();
    matches!(
        name.as_str(),
        "coretemp" | "k10temp" | "zenpower" | "cpu_thermal"
    )
}

struct Probe {
    sensor: Sensor,
    file: PathBuf,
    /// `None` while the file cannot be read.
    value: Option<f64>,
}

/// The sensors, found once in a while and then only read, the slow ones seldom.
#[derive(Default)]
pub struct Sensors {
    found: Option<Instant>,
    probes: Vec<Probe>,
    /// When each chip that is slow to answer was last asked.
    slow: HashMap<PathBuf, Instant>,
}

impl Sensors {
    /// Those of `kind`, or all of them. A slow chip is asked again after `kept_for`.
    pub fn read(
        &mut self,
        class: &Path,
        kind: Option<SensorKind>,
        kept_for: Duration,
    ) -> Vec<Sensor> {
        let wanted = |p: &Probe| kind.is_none_or(|k| k == p.sensor.kind);
        if self.found.is_none_or(|at| at.elapsed() >= FOUND_FOR) {
            self.find(class);
        } else {
            let chip = |p: &Probe| p.file.parent().map(Path::to_owned);
            let due: HashSet<PathBuf> = self
                .probes
                .iter()
                .filter(|p| wanted(p))
                .filter_map(chip)
                .filter(|c| {
                    let asked = self.slow.get(c);
                    asked.is_none_or(|at| at.elapsed() >= kept_for)
                })
                .collect();
            for dir in due {
                let started = Instant::now();
                let probes = self.probes.iter_mut().filter(|p| wanted(p));
                for probe in probes.filter(|p| p.file.parent() == Some(&dir)) {
                    probe.value = reading(probe.sensor.kind, &probe.file);
                }
                self.note(dir, started);
            }
        }
        let read = self.probes.iter().filter(|p| wanted(p));
        read.filter_map(|p| {
            Some(Sensor {
                value: p.value?,
                ..p.sensor.clone()
            })
        })
        .collect()
    }

    fn find(&mut self, class: &Path) {
        let mut slow = Vec::new();
        let found = collect(class, |chip, dir| {
            let started = Instant::now();
            let sensors = chip_sensors(chip, dir);
            slow.push((dir.to_owned(), started, started.elapsed()));
            sensors
        });
        self.slow.clear();
        for (dir, at, took) in slow {
            // The processor's temperature is shown in the top bar, so it is never held back.
            if took > SLOW && !is_processor(&dir) {
                self.slow.insert(dir, at);
            }
        }
        let probe = |(sensor, file): (Sensor, PathBuf)| Probe {
            value: Some(sensor.value),
            sensor,
            file,
        };
        self.probes = found.into_iter().map(probe).collect();
        self.found = Some(Instant::now());
    }

    fn note(&mut self, chip: PathBuf, started: Instant) {
        if started.elapsed() > SLOW && !is_processor(&chip) {
            self.slow.insert(chip, started);
        } else {
            self.slow.remove(&chip);
        }
    }
}

/// Every sensor, read now.
#[cfg(test)]
fn sensors(class: &Path) -> Vec<Sensor> {
    Sensors::default().read(class, None, Duration::ZERO)
}

fn collect(
    class: &Path,
    mut read: impl FnMut(&str, &Path) -> Vec<(Sensor, PathBuf)>,
) -> Vec<(Sensor, PathBuf)> {
    let chips: Vec<(String, _)> = numbered(class, "hwmon")
        .into_iter()
        .filter_map(|h| {
            let dir = class.join(h);
            Some((text(dir.join("name"))?, dir))
        })
        .collect();
    // Dell has two drivers for the same fans and temperatures.
    let has_ddv = chips.iter().any(|(chip, _)| chip == "dell_ddv");
    let mut sensors = Vec::new();
    for (chip, dir) in &chips {
        if has_ddv && chip.starts_with("dell_smm") {
            continue;
        }
        sensors.extend(read(chip, dir));
    }
    sensors.sort_by_key(|(sensor, _)| rank(sensor));
    // Two of a kind are told apart by a number.
    let mut seen: Vec<String> = Vec::new();
    for (sensor, _) in &mut sensors {
        let before = seen.iter().filter(|l| **l == sensor.label).count();
        seen.push(sensor.label.clone());
        if before > 0 {
            sensor.label = format!("{} {}", sensor.label, before + 1);
        }
    }
    sensors
}

/// Lists the processor's temperature from the thermal zones when no chip gives it, under
/// the same name: the top bar looks for it by that.
pub fn with_processor(mut sensors: Vec<Sensor>, thermal: &Path) -> Vec<Sensor> {
    if !sensors.iter().any(|s| s.label == PROCESSOR) {
        sensors.splice(
            0..0,
            package_zone(thermal).map(|value| Sensor {
                label: PROCESSOR.to_owned(),
                kind: SensorKind::Temperature,
                value,
                limit: None,
            }),
        );
    }
    sensors
}

/// The processor temperature on machines that only offer thermal zones.
pub fn package_zone(thermal: &Path) -> Option<f64> {
    numbered(thermal, "thermal_zone")
        .iter()
        .find_map(|zone| {
            let dir = thermal.join(zone);
            let kind = text(dir.join("type"))?;
            matches!(
                kind.as_str(),
                "x86_pkg_temp" | "cpu-thermal" | "cpu_thermal"
            )
            .then(|| number::<f64>(dir.join("temp")))?
        })
        .map(|milli| milli / 1000.0)
        .filter(|t| *t > 0.0 && *t < 125.0)
}

#[cfg(test)]
mod tests {
    use super::super::tests::Tree;
    use super::*;

    fn tree_of(name: &str, battery: &str, files: &[(&str, &str)]) -> Tree {
        let tree = Tree::new(name, &[]);
        tree.file(&format!("{battery}/type"), "Battery\n");
        for (file, value) in files {
            tree.file(&format!("{battery}/{file}"), value);
        }
        tree
    }

    #[test]
    fn a_limit_is_the_critical_temperature_else_the_highest() {
        let tree = Tree::new(
            "limits",
            &[
                ("hwmon0/name", "nvme\n"),
                ("hwmon0/temp1_input", "40000\n"),
                ("hwmon0/temp1_crit", "87850\n"),
                ("hwmon0/temp1_max", "84850\n"),
                ("hwmon1/name", "drivetemp\n"),
                ("hwmon1/temp1_input", "30000\n"),
                // An unset register, then nonsense.
                ("hwmon1/temp1_crit", "0\n"),
                ("hwmon1/temp1_max", "60000\n"),
                ("hwmon2/name", "acpitz\n"),
                ("hwmon2/temp1_input", "30000\n"),
                ("hwmon2/temp1_crit", "210000\n"),
            ],
        );
        let limits: Vec<_> = sensors(tree.path())
            .into_iter()
            .map(|s| (s.label, s.limit))
            .collect();
        let of = |label: &str| limits.iter().find(|l| l.0 == label).unwrap().1;
        assert_eq!(
            (of("SSD"), of("Disk"), of("Motherboard")),
            (Some(87.85), Some(60.0), None)
        );
    }

    /// The top bar finds the processor's history by this exact label.
    #[test]
    fn the_processor_is_labelled_processor_whatever_reports_it() {
        let chips: [&[(&str, &str)]; 4] = [
            &[
                ("hwmon0/name", "coretemp\n"),
                ("hwmon0/temp1_label", "Package id 0\n"),
                ("hwmon0/temp1_input", "50000\n"),
            ],
            &[
                ("hwmon0/name", "k10temp\n"),
                ("hwmon0/temp1_label", "Tctl\n"),
                ("hwmon0/temp1_input", "50000\n"),
            ],
            &[
                ("hwmon0/name", "cpu_thermal\n"),
                ("hwmon0/temp1_input", "50000\n"),
            ],
            // No chip at all, only a thermal zone.
            &[
                ("thermal_zone0/type", "x86_pkg_temp\n"),
                ("thermal_zone0/temp", "50000\n"),
            ],
        ];
        for (i, files) in chips.iter().enumerate() {
            let tree = Tree::new(&format!("processor-{i}"), files);
            let found = with_processor(sensors(tree.path()), tree.path());
            let labels: Vec<_> = found.iter().map(|s| (s.label.as_str(), s.value)).collect();
            assert_eq!(labels, [("Processor", 50.0)], "{files:?}");
        }
    }

    #[test]
    fn a_battery_that_counts_charge() {
        let tree = tree_of(
            "charge",
            "BAT0",
            &[
                ("status", "Discharging\n"),
                ("capacity", "80\n"),
                ("charge_now", "3000000\n"),
                ("charge_full", "3600000\n"),
                ("charge_full_design", "4000000\n"),
                ("current_now", "1000000\n"),
                ("voltage_now", "12000000\n"),
                ("voltage_min_design", "11000000\n"),
                ("cycle_count", "392\n"),
                ("technology", "Li-poly\n"),
                ("manufacturer", "Example\n"),
                ("model_name", "EX45\n"),
                ("temp", "355\n"),
                // The kernel's verdict, which is not the health in percent.
                ("health", "Good\n"),
            ],
        );
        assert_eq!(
            batteries(tree.path()),
            [Battery {
                name: "BAT0".into(),
                state: BatteryState::Discharging,
                charge_pct: 80.0,
                health_pct: Some(90.0),
                cycles: Some(392),
                watts: Some(12.0),
                seconds_left: Some(10_800),
                full_wh: Some(3600000.0 / 1e6 * 11.0),
                design_wh: Some(44.0),
                volts: Some(12.0),
                technology: Some("Li-poly".into()),
                maker: Some("Example".into()),
                model: Some("EX45".into()),
                temp_c: Some(35.5),
            }]
        );
    }

    #[test]
    fn a_battery_that_counts_energy() {
        let tree = tree_of(
            "energy",
            "BAT1",
            &[
                ("status", "Charging\n"),
                ("energy_now", "20000000\n"),
                ("energy_full", "40000000\n"),
                ("energy_full_design", "50000000\n"),
                ("power_now", "10000000\n"),
            ],
        );
        let found = &batteries(tree.path())[0];
        // No capacity file, so it follows from the energy.
        assert_eq!((found.charge_pct, found.health_pct), (50.0, Some(80.0)));
        assert_eq!((found.watts, found.seconds_left), (Some(10.0), Some(7200)));
        assert_eq!((found.full_wh, found.design_wh), (Some(40.0), Some(50.0)));
        assert_eq!(
            (found.cycles, found.volts, found.temp_c),
            (None, None, None)
        );
    }

    #[test]
    fn nonsense_and_missing_values_are_dropped() {
        let tree = tree_of(
            "nonsense",
            "BAT0",
            &[
                ("status", "Full\n"),
                ("capacity", "100\n"),
                ("charge_full", "9000000\n"),
                ("charge_full_design", "1000000\n"),
                ("current_now", "0\n"),
                ("voltage_now", "-1\n"),
                ("cycle_count", "0\n"),
                ("temp", "0\n"),
                ("technology", "Unknown\n"),
            ],
        );
        let found = &batteries(tree.path())[0];
        assert_eq!(
            (found.health_pct, found.watts, found.seconds_left),
            (None, None, None)
        );
        assert_eq!(
            (found.volts, found.full_wh, found.cycles),
            (None, None, None)
        );
        assert_eq!((found.temp_c, &found.technology), (None, &None));
    }

    #[test]
    fn mice_chargers_and_empty_bays_are_not_batteries() {
        let tree = Tree::new(
            "others",
            &[
                ("AC/type", "Mains\n"),
                ("hid-mouse/type", "Battery\n"),
                ("hid-mouse/scope", "Device\n"),
                ("hid-mouse/capacity", "50\n"),
                ("BAT1/type", "Battery\n"),
                ("BAT1/present", "0\n"),
                // Says nothing about how full it is.
                ("BAT2/type", "Battery\n"),
            ],
        );
        assert_eq!(batteries(tree.path()), []);
        assert_eq!(batteries(Path::new("/nonexistent")), []);
    }

    fn labels(sensors: &[Sensor]) -> Vec<(&str, f64)> {
        sensors
            .iter()
            .map(|s| (s.label.as_str(), s.value))
            .collect()
    }

    #[test]
    fn sensors_are_named_once_and_absurd_ones_dropped() {
        let chip = |n: u32, file: &str| format!("hwmon{n}/{file}");
        let files: Vec<(String, &str)> = [
            (0, "name", "nvme"),
            (0, "temp1_input", "40000"),
            (0, "temp1_label", "Composite"),
            (0, "temp2_input", "40000"),
            (0, "temp2_label", "Sensor 1"),
            (1, "name", "coretemp"),
            (1, "temp1_input", "91000"),
            (1, "temp1_label", "Package id 0"),
            (1, "temp2_input", "90000"),
            (1, "temp2_label", "Core 0"),
            (2, "name", "dell_ddv"),
            (2, "fan1_input", "4360"),
            (2, "fan1_label", "CPU Fan"),
            (2, "temp1_input", "0"),
            (2, "temp1_label", "Ambient"),
            (2, "temp2_input", "56000"),
            (2, "temp2_label", "SODIMM"),
            (2, "temp3_input", "52000"),
            (2, "temp3_label", "Unknown"),
            (10, "name", "dell_smm"),
            (10, "fan1_input", "4360"),
            (10, "temp1_input", "75000"),
            (3, "name", "nvme"),
            (3, "temp1_input", "255000"),
            (4, "name", "nvme"),
            (4, "temp1_input", "38000"),
        ]
        .iter()
        .map(|&(n, file, value)| (chip(n, file), value))
        .collect();
        let files: Vec<(&str, &str)> = files.iter().map(|(p, v)| (p.as_str(), *v)).collect();
        let tree = Tree::new("hwmon", &files);
        assert_eq!(
            labels(&sensors(tree.path())),
            [
                ("Processor", 91.0),
                ("Processor fan", 4360.0),
                ("Memory area", 56.0),
                ("SSD", 40.0),
                ("SSD 2", 38.0),
            ]
        );
        assert_eq!(sensors(Path::new("/nonexistent")), []);
    }

    #[test]
    fn amd_prefers_the_die_temperature_and_a_thermal_zone_stands_in() {
        let tree = Tree::new(
            "k10",
            &[
                ("hwmon0/name", "k10temp"),
                ("hwmon0/temp1_input", "60000"),
                ("hwmon0/temp1_label", "Tctl"),
                ("hwmon0/temp2_input", "50000"),
                ("hwmon0/temp2_label", "Tdie"),
                ("thermal/thermal_zone0/type", "acpitz"),
                ("thermal/thermal_zone0/temp", "20000"),
                ("thermal/thermal_zone1/type", "x86_pkg_temp"),
                ("thermal/thermal_zone1/temp", "61000"),
            ],
        );
        assert_eq!(labels(&sensors(tree.path())), [("Processor", 50.0)]);
        assert_eq!(package_zone(&tree.path().join("thermal")), Some(61.0));
    }
}
