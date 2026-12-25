//! The cards under a resource page's graphs: that part's own details. A line the machine
//! does not report is left out.
use super::palette::Ink;
use super::words;
use crate::format::{self};
use perch_proto::*;

#[derive(Debug, Clone, PartialEq)]
pub struct Meter {
    pub label: String,
    pub value: String,
    /// 0..=1.
    pub fraction: f64,
    pub ink: Ink,
    /// A small line under the bar.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Panel {
    pub title: &'static str,
    pub sub: String,
    /// At the right of the title.
    pub aside: String,
    /// Good, Fair or Poor, marked on a three-part bar.
    pub quality: Option<HealthGrade>,
    pub meters: Vec<Meter>,
    pub facts: Vec<(String, String)>,
    /// The meters stand side by side across the whole page.
    pub wide: bool,
}

/// What the panels are drawn from.
pub struct Sources<'a> {
    pub totals: &'a Totals,
    pub hardware: Option<&'a Hardware>,
    /// The longest the sensors have read in the range on screen.
    pub history: Option<&'a History>,
    pub admin: Option<&'a AdminReading>,
}

fn meter(label: impl Into<String>, value: String, fraction: f64, ink: Ink) -> Meter {
    Meter {
        label: label.into(),
        value,
        fraction: if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        },
        ink,
        note: None,
    }
}

fn fact(facts: &mut Vec<(String, String)>, label: &str, value: Option<String>) {
    if let Some(value) = value.filter(|v| !v.is_empty()) {
        facts.push((label.to_string(), value));
    }
}

fn celsius(value: f64) -> String {
    format!("{value:.0} °C")
}

pub fn panels(kind: CardKind, sources: &Sources) -> Vec<Panel> {
    match kind {
        CardKind::Cpu | CardKind::Apps => Vec::new(),
        CardKind::Memory => memory(sources),
        CardKind::Gpu => gpu(sources),
        CardKind::Disk => disk(sources),
        CardKind::Network => network(sources),
        CardKind::Temperature => temperature(sources),
        CardKind::Battery => battery(sources),
    }
}

fn memory(sources: &Sources) -> Vec<Panel> {
    let t = sources.totals;
    let of = |v: u64| format::ratio(v, t.mem_total);
    let mut meters = vec![
        meter(
            "Used by apps",
            format::bytes(t.mem_used),
            of(t.mem_used),
            Ink::Memory,
        ),
        meter(
            "Cache, given back when needed",
            format::bytes(t.mem_cached),
            of(t.mem_cached),
            Ink::Cache,
        ),
    ];
    if t.swap_total > 0 {
        let value = format!(
            "{} of {}",
            format::bytes(t.swap_used),
            format::bytes(t.swap_total)
        );
        let fraction = format::ratio(t.swap_used, t.swap_total);
        meters.push(meter("Swap, on the disk", value, fraction, Ink::Rest));
    }
    let goes = Panel {
        title: "Where memory goes",
        sub: "Cache makes apps open faster. It is not a problem.".to_string(),
        meters,
        ..Panel::default()
    };
    let mut facts = Vec::new();
    let info = sources
        .hardware
        .map(|h| h.memory.clone())
        .unwrap_or_default();
    let kind = info.kind.map_or_else(String::new, |k| format!(" {k}"));
    fact(
        &mut facts,
        "Installed",
        Some(format!("{}{kind}", format::bytes(t.mem_total))),
    );
    fact(
        &mut facts,
        "Speed",
        info.speed_mts.map(|s| format!("{s} MT/s")),
    );
    let slots = info.slots_used.zip(info.slots_total);
    fact(
        &mut facts,
        "Slots",
        slots.map(|(u, n)| format!("{u} of {n} used")),
    );
    fact(&mut facts, "Form", info.form_factor);
    fact(&mut facts, "Detail", info.type_detail);
    let sub = match slots {
        Some((used, total)) if used < total => "A slot is empty, so you can add more.",
        Some(_) => "Every slot is filled.",
        None => "What is fitted.",
    };
    let modules = Panel {
        title: "Memory modules",
        sub: sub.to_string(),
        facts,
        ..Panel::default()
    };
    vec![goes, modules]
}

fn gpu(sources: &Sources) -> Vec<Panel> {
    let Some(gpu) = sources.hardware.and_then(|h| h.gpus.first()) else {
        return Vec::new();
    };
    let meters = gpu
        .engines
        .iter()
        .map(|e| {
            let label = match e.kind {
                EngineKind::Render => "Drawing windows and pages",
                EngineKind::Video => "Playing video",
                EngineKind::Copy => "Copying",
                EngineKind::Compute => "Computing",
            };
            let value = super::series::percent(e.busy_pct);
            meter(label, value, e.busy_pct / 100.0, Ink::Gpu)
        })
        .collect::<Vec<_>>();
    let sub = match gpu
        .engines
        .iter()
        .max_by(|a, b| a.busy_pct.total_cmp(&b.busy_pct))
    {
        None => "This driver does not say what it is doing.",
        Some(e) if e.busy_pct < 1.0 => "Resting.",
        Some(GpuEngine {
            kind: EngineKind::Video,
            ..
        }) => "Mostly playing video.",
        Some(GpuEngine {
            kind: EngineKind::Compute,
            ..
        }) => "Mostly computing.",
        Some(_) => "Mostly drawing the screen.",
    };
    let mut panels = vec![Panel {
        title: "What the GPU is doing",
        sub: sub.to_string(),
        meters,
        ..Panel::default()
    }];
    let mut facts = Vec::new();
    fact(&mut facts, "Model", Some(gpu.name.clone()));
    let speed = gpu.mhz.map(|now| match gpu.max_mhz {
        Some(max) => format!("{now:.0} of {max:.0} MHz"),
        None => format!("{now:.0} MHz"),
    });
    fact(&mut facts, "Speed", speed);
    let memory = gpu.mem_used.map(|used| match gpu.mem_total {
        Some(total) => format!("{} of {}", format::bytes(used), format::bytes(total)),
        None => format!("{}, shared", format::bytes(used)),
    });
    fact(&mut facts, "Memory", memory);
    fact(&mut facts, "Driver", gpu.driver.clone());
    fact(&mut facts, "Temperature", gpu.temp_c.map(celsius));
    fact(&mut facts, "Power", gpu.watts.map(|w| format!("{w:.1} W")));
    if gpu.own_only {
        fact(&mut facts, "Counted", Some("Your apps only".to_string()));
    }
    let sub = match gpu.mem_total {
        None => "Built into the processor.",
        Some(_) => "A graphics card with its own memory.",
    };
    panels.push(Panel {
        title: "Graphics hardware",
        sub: sub.to_string(),
        facts,
        ..Panel::default()
    });
    panels
}

fn disk(sources: &Sources) -> Vec<Panel> {
    let t = sources.totals;
    let filesystems = sources.hardware.map_or(&[][..], |h| &h.filesystems[..]);
    let drives = sources.hardware.map_or(&[][..], |h| &h.drives[..]);
    let space =
        |used: u64, total: u64| format!("{} of {}", format::bytes(used), format::bytes(total));
    let mut meters: Vec<Meter> = filesystems
        .iter()
        .take(4)
        .map(|f| {
            let name = match f.mount.as_str() {
                "/" => "System and your files",
                "/boot" | "/boot/efi" => "Startup files",
                "/home" => "Your files",
                mount => mount,
            };
            let fraction = format::ratio(f.used, f.total);
            meter(name, space(f.used, f.total), fraction, Ink::Disk)
        })
        .collect();
    if meters.is_empty() {
        let fraction = format::ratio(t.disk_used, t.disk_total);
        meters.push(meter(
            "System and your files",
            space(t.disk_used, t.disk_total),
            fraction,
            Ink::Disk,
        ));
    }
    let free = format::bytes(t.disk_total.saturating_sub(t.disk_used));
    let mut panels = vec![Panel {
        title: "Space",
        sub: format!("{free} is free."),
        meters,
        ..Panel::default()
    }];
    let mut facts = Vec::new();
    let many = drives.len() > 1;
    for drive in drives.iter().take(3) {
        let kind = match drive.kind {
            DriveKind::Nvme => "NVMe",
            DriveKind::Ssd => "SSD",
            DriveKind::Hdd => "Hard disk",
        };
        let model = drive.model.clone().unwrap_or_else(|| drive.name.clone());
        let label = if many { drive.name.as_str() } else { "Drive" };
        fact(&mut facts, label, Some(model));
        let removable = if drive.removable { ", removable" } else { "" };
        fact(
            &mut facts,
            "Type",
            Some(format!("{kind}, {}{removable}", format::bytes(drive.size))),
        );
        fact(&mut facts, "Temperature", drive.temp_c.map(celsius));
        fact(
            &mut facts,
            "Busy",
            Some(super::series::percent(drive.busy_pct)),
        );
        let health = sources
            .admin
            .and_then(|a| a.drives.iter().find(|d| d.name == drive.name));
        if let Some(health) = health {
            drive_health(&mut facts, health, many.then_some(drive.name.as_str()));
        }
        if !many {
            fact(
                &mut facts,
                "Read since start",
                Some(format::bytes(drive.read_total)),
            );
            fact(
                &mut facts,
                "Written since start",
                Some(format::bytes(drive.write_total)),
            );
        }
    }
    if !facts.is_empty() {
        panels.push(Panel {
            title: if many { "Drives" } else { "Drive" },
            sub: "What the files are kept on.".to_string(),
            facts,
            ..Panel::default()
        });
    }
    panels
}

/// What the drive says about itself, which only `perch-admin` may ask. With several drives
/// there is room for one line each.
fn drive_health(facts: &mut Vec<(String, String)>, health: &DriveHealth, of: Option<&str>) {
    let verdict = health
        .healthy
        .map(|ok| if ok { "Good" } else { "Failing" }.to_string());
    let worn = health.worn_pct.map(|p| format!("{p}% of rated life used"));
    if let Some(name) = of {
        let both: Vec<String> = verdict.into_iter().chain(worn).collect();
        fact(facts, &format!("{name} health"), Some(both.join(", ")));
        return;
    }
    fact(facts, "Health", verdict);
    fact(facts, "Wear", worn);
    let hours = health.power_on_hours.map(|h| match h {
        0..48 => format!("{h} hours"),
        _ => format!("{} days", h / 24),
    });
    fact(facts, "Powered on", hours);
    fact(
        facts,
        "Written in its life",
        health.written.map(format::bytes),
    );
    let count = |n: Option<u64>| n.map(|n| n.to_string());
    fact(facts, "Sudden power-offs", count(health.unsafe_shutdowns));
    fact(facts, "Media errors", count(health.media_errors));
}

fn network(sources: &Sources) -> Vec<Panel> {
    let t = sources.totals;
    let health = &t.health;
    let mut facts = Vec::new();
    fact(
        &mut facts,
        "Latency",
        health.latency_ms.map(|v| format!("{v:.0} ms")),
    );
    fact(
        &mut facts,
        "Jitter",
        health.jitter_ms.map(|v| format!("{v:.0} ms")),
    );
    fact(
        &mut facts,
        "Packets lost",
        health.loss_pct.map(|v| format!("{v:.0}%")),
    );
    fact(
        &mut facts,
        "Name lookup",
        health.dns_ms.map(|v| format!("{v:.0} ms")),
    );
    let sub = match health.grade {
        HealthGrade::Unknown => "Not checked yet.",
        HealthGrade::Good => "Good for video calls and games.",
        HealthGrade::Fair => "Fine for most things; calls may stutter.",
        HealthGrade::Poor => "Calls and games will suffer.",
    };
    let check = Panel {
        title: "Internet health",
        sub: sub.to_string(),
        quality: (health.grade != HealthGrade::Unknown).then_some(health.grade),
        facts,
        ..Panel::default()
    };

    let links = sources.hardware.map_or(&[][..], |h| &h.links[..]);
    let route = health.route.as_ref();
    let link = route
        .and_then(|r| links.iter().find(|l| l.name == r.interface))
        .or_else(|| links.iter().find(|l| l.up && l.kind != LinkKind::Vpn));
    let mut facts = Vec::new();
    let kind = link.map(|l| match l.kind {
        LinkKind::Wifi => "Wi-Fi",
        LinkKind::Ethernet => "Cable",
        LinkKind::Vpn => "VPN",
        LinkKind::Other => "Other",
    });
    let name = health.wifi.as_ref().map(|w| format!("Wi-Fi, {}", w.ssid));
    fact(
        &mut facts,
        "Connection",
        name.or_else(|| kind.map(String::from)),
    );
    fact(
        &mut facts,
        "Signal",
        health.wifi.as_ref().map(|w| format!("{}%", w.signal_pct)),
    );
    let vpn = route.map(|r| {
        if r.vpn {
            "Through a VPN"
        } else {
            "Direct, no VPN"
        }
    });
    fact(&mut facts, "Route", vpn.map(String::from));
    fact(
        &mut facts,
        "Link speed",
        link.and_then(|l| l.speed_mbps).map(|s| format!("{s} Mb/s")),
    );
    fact(&mut facts, "Interface", link.map(|l| l.name.clone()));
    fact(
        &mut facts,
        "Address",
        link.and_then(|l| l.addresses.first().cloned()),
    );
    let used = format::bytes(t.net_down_total + t.net_up_total);
    fact(&mut facts, "Used since start", Some(used));
    let connection = Panel {
        title: "Connection",
        sub: "How this computer is online.".to_string(),
        facts,
        ..Panel::default()
    };
    vec![check, connection]
}

fn temperature(sources: &Sources) -> Vec<Panel> {
    let sensors = sources.hardware.map_or(&[][..], |h| &h.sensors[..]);
    let inks = [
        Ink::Gpu,
        Ink::App(5),
        Ink::Disk,
        Ink::Battery,
        Ink::App(7),
        Ink::App(6),
    ];
    let temperatures = sensors.iter().filter(|s| s.kind == SensorKind::Temperature);
    let meters: Vec<Meter> = temperatures
        .zip(inks.into_iter().cycle())
        .take(8)
        .map(|(sensor, ink)| {
            let limit = sensor.limit.unwrap_or(100.0);
            let highest = sources.history.and_then(|h| {
                let series = h.temperatures.iter().find(|s| s.label == sensor.label)?;
                series.values.iter().flatten().copied().reduce(f32::max)
            });
            let highest = highest.map(|v| format!("Highest {}", celsius(f64::from(v))));
            let at = sensor.limit.map(|l| format!("limit {}", celsius(l)));
            let note: Vec<String> = [highest, at].into_iter().flatten().collect();
            Meter {
                note: (!note.is_empty()).then(|| note.join(", ")),
                ..meter(
                    sensor.label.clone(),
                    celsius(sensor.value),
                    sensor.value / limit,
                    ink,
                )
            }
        })
        .collect();
    if meters.is_empty() {
        return Vec::new();
    }
    let fans: Vec<String> = sensors
        .iter()
        .filter(|s| s.kind == SensorKind::Fan)
        .map(|s| format!("{} at {:.0} rpm", s.label, s.value))
        .collect();
    vec![Panel {
        title: "Each sensor",
        sub: "A full bar means the part is at its limit and will slow down.".to_string(),
        aside: fans.join(", "),
        meters,
        wide: true,
        ..Panel::default()
    }]
}

fn battery(sources: &Sources) -> Vec<Panel> {
    let Some(battery) = sources.hardware.and_then(|h| h.batteries.first()) else {
        return Vec::new();
    };
    let mut meters = Vec::new();
    match (battery.full_wh, battery.design_wh, battery.health_pct) {
        (Some(full), Some(design), _) if design > 0.0 => {
            let value = format!("{full:.1} of {design:.1} Wh");
            meters.push(meter("Holds now", value, full / design, Ink::Battery));
        }
        (_, _, Some(health)) => {
            let value = format!("{health:.0}%");
            meters.push(meter("Holds now", value, health / 100.0, Ink::Battery));
        }
        _ => {}
    }
    if let Some(temp) = battery.temp_c {
        meters.push(meter("Temperature", celsius(temp), temp / 60.0, Ink::Gpu));
    }
    let worn = battery.health_pct.map(|h| match h {
        h if h >= 80.0 => format!("Holds {h:.0}% of what it did new. That is good."),
        h if h >= 60.0 => format!("Holds {h:.0}% of what it did new. It is worn."),
        h => format!("Holds {h:.0}% of what it did new. It holds much less than it did."),
    });
    let health = Panel {
        title: "Battery health",
        sub: worn.unwrap_or_else(|| "The battery does not say how worn it is.".to_string()),
        meters,
        ..Panel::default()
    };
    let mut facts = Vec::new();
    let state = match battery.state {
        BatteryState::Charging => "Charging",
        BatteryState::Discharging => "In use, not charging",
        BatteryState::Full => "Full",
        BatteryState::NotCharging => "Plugged in, holding",
        BatteryState::Unknown => "",
    };
    fact(&mut facts, "State", Some(state.to_string()));
    fact(
        &mut facts,
        "Charge",
        Some(format!("{:.0}%", battery.charge_pct)),
    );
    let left = battery.seconds_left.map(format::duration);
    let until = match battery.state {
        BatteryState::Charging => "Full in",
        _ => "Time left",
    };
    fact(&mut facts, until, left);
    fact(
        &mut facts,
        "Power",
        battery.watts.map(|w| format!("{w:.1} W")),
    );
    fact(
        &mut facts,
        "Charge cycles",
        battery.cycles.map(|c| c.to_string()),
    );
    fact(
        &mut facts,
        "Voltage",
        battery.volts.map(|v| format!("{v:.1} V")),
    );
    fact(&mut facts, "Type", battery.technology.clone());
    let maker: Vec<String> = [battery.maker.clone(), battery.model.clone()]
        .into_iter()
        .flatten()
        .collect();
    fact(&mut facts, "Maker", Some(maker.join(" ")));
    let details = Panel {
        title: "Battery details",
        sub: words::battery(sources.hardware, sources.totals.battery),
        facts,
        ..Panel::default()
    };
    vec![health, details]
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    fn all(hardware: Option<&Hardware>, totals: &Totals) -> Vec<(CardKind, Vec<Panel>)> {
        use CardKind::*;
        let sources = Sources {
            totals,
            hardware,
            history: None,
            admin: None,
        };
        [Memory, Gpu, Disk, Network, Temperature, Battery]
            .map(|k| (k, panels(k, &sources)))
            .to_vec()
    }

    #[test]
    fn every_part_of_a_whole_machine_has_its_cards() {
        let (hardware, totals) = (fixtures::hardware(), fixtures::totals());
        for (kind, panels) in all(Some(&hardware), &totals) {
            assert!(!panels.is_empty(), "{kind:?}");
            for panel in panels {
                assert!(
                    !panel.meters.is_empty() || !panel.facts.is_empty(),
                    "{kind:?} {}",
                    panel.title
                );
                assert!(panel.facts.iter().all(|(_, v)| !v.is_empty()));
                assert!(panel
                    .meters
                    .iter()
                    .all(|m| (0.0..=1.0).contains(&m.fraction)));
            }
        }
    }

    #[test]
    fn an_unlocked_drive_says_how_it_is() {
        let (hardware, totals) = (fixtures::hardware(), fixtures::totals());
        let admin = AdminReading {
            drives: vec![DriveHealth {
                name: hardware.drives[0].name.clone(),
                healthy: Some(true),
                worn_pct: Some(3),
                power_on_hours: Some(240),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut sources = Sources {
            totals: &totals,
            hardware: Some(&hardware),
            history: None,
            admin: None,
        };
        let facts = |sources: &Sources| {
            let panels = panels(CardKind::Disk, sources);
            panels.into_iter().flat_map(|p| p.facts).collect::<Vec<_>>()
        };
        let locked = facts(&sources);
        assert!(!locked.iter().any(|f| f.0.contains("ealth")));
        sources.admin = Some(&admin);
        let unlocked = facts(&sources);
        assert!(unlocked.len() > locked.len());
        assert!(unlocked.iter().any(|f| f.1.contains("Good")));
    }

    #[test]
    fn nothing_is_made_up_for_a_machine_that_reports_nothing() {
        let out = all(None, &Totals::default());
        for (kind, panels) in out {
            match kind {
                CardKind::Gpu | CardKind::Temperature | CardKind::Battery => {
                    assert!(panels.is_empty(), "{kind:?}")
                }
                _ => {
                    let facts = panels.iter().flat_map(|p| &p.facts);
                    let zeros = ["Speed", "Slots", "Latency", "Signal", "Route"];
                    assert!(facts.map(|f| f.0.as_str()).all(|l| !zeros.contains(&l)));
                }
            }
        }
    }
}
