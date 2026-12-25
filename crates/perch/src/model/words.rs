//! One plain sentence for each card, worked out from its own numbers, and the verdict on
//! the whole machine.
use super::series::{clock, of_app, percent};
use crate::format::{self, Units};
use perch_proto::*;

/// The processor's temperature limit, or the usual one where it gives none.
pub fn heat_limit(hardware: Option<&Hardware>) -> f64 {
    hardware
        .and_then(|h| {
            h.sensors
                .iter()
                .filter(|s| s.kind == SensorKind::Temperature)
                .find_map(|s| s.limit)
        })
        .unwrap_or(95.0)
}

fn fan(hardware: Option<&Hardware>) -> Option<f64> {
    let sensors = &hardware?.sensors;
    let fan = sensors.iter().find(|s| s.kind == SensorKind::Fan);
    fan.map(|s| s.value)
}

/// What is wrong with the machine now, worst first, as a title and a reason.
pub fn trouble(
    totals: &Totals,
    hardware: Option<&Hardware>,
    limits: &Limits,
) -> Option<(&'static str, String)> {
    let used = |part: u64, whole: u64| format::ratio(part, whole) * 100.0;
    if used(totals.mem_used, totals.mem_total) >= limits.ram.red {
        let free = format::bytes(totals.mem_total.saturating_sub(totals.mem_used));
        return Some(("Memory is nearly full", format!("Only {free} is free.")));
    }
    if used(totals.disk_used, totals.disk_total) >= limits.disk.red {
        let free = format::bytes(totals.disk_total.saturating_sub(totals.disk_used));
        return Some(("The disk is nearly full", format!("Only {free} is free.")));
    }
    let limit = heat_limit(hardware);
    if let Some(temp) = totals.temp_c.filter(|&t| t >= limit - 5.0) {
        let reason = format!("The processor is at {temp:.0} °C and may slow down.");
        return Some(("Running hot", reason));
    }
    if totals.cpu.used >= limits.cpu.red {
        let reason = "Something is using nearly all of the processor.".to_string();
        return Some(("The processor is flat out", reason));
    }
    if totals.health.grade == HealthGrade::Poor {
        let reason = "The connection is slow or losing data.".to_string();
        return Some(("The internet is poor", reason));
    }
    None
}

/// The status card's title and sentence.
pub fn verdict(
    totals: &Totals,
    hardware: Option<&Hardware>,
    limits: &Limits,
) -> (bool, &'static str, String) {
    match trouble(totals, hardware, limits) {
        Some((title, reason)) => (false, title, reason),
        None => {
            let free = format::bytes(totals.mem_total.saturating_sub(totals.mem_used));
            let text = format!("{free} of memory free, and nothing is close to its limit.");
            (true, "Running well", text)
        }
    }
}

/// `offset` is the local time zone's seconds east of UTC.
pub fn cpu(totals: &Totals, history: Option<&History>, offset: i64) -> String {
    let now = totals.cpu.used;
    let grade = match now {
        u if u < 50.0 => "Plenty to spare.",
        u if u < 85.0 => "Busy.",
        _ => "Close to its limit.",
    };
    let Some(history) = history else {
        return grade.to_string();
    };
    let peak = history
        .cpu
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|v| (i, v)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let Some((i, value)) = peak else {
        return grade.to_string();
    };
    let back = (HISTORY_POINTS - 1 - i.min(HISTORY_POINTS - 1)) as u64 * history.range.seconds()
        / HISTORY_POINTS as u64;
    let at = (history.end_ms / 1000).saturating_sub(back) as i64 + offset;
    let biggest = history
        .apps
        .iter()
        .filter_map(|a| {
            of_app(a, CardKind::Cpu)
                .get(i)
                .copied()
                .flatten()
                .map(|v| (a, v))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, v)| *v >= 0.5);
    let mostly = biggest.map_or_else(String::new, |(a, _)| format!(", mostly {}", a.name));
    format!(
        "{grade} Highest was {} at {}{mostly}.",
        percent(f64::from(value)),
        clock(at, false)
    )
}

pub fn memory(totals: &Totals, limits: &Limits) -> String {
    let free = format::bytes(totals.mem_total.saturating_sub(totals.mem_used));
    let total = format::bytes(totals.mem_total);
    let full = format::ratio(totals.mem_used, totals.mem_total) * 100.0 >= limits.ram.amber;
    let grade = if full {
        "Getting full."
    } else {
        "Nothing to worry about."
    };
    format!("{free} free of {total}. {grade}")
}

pub fn gpu(hardware: Option<&Hardware>) -> String {
    let Some(gpu) = hardware.and_then(|h| h.gpus.first()) else {
        return String::new();
    };
    let doing = match gpu.busy_pct {
        None => "This driver does not say how busy it is.",
        Some(busy) if busy < 40.0 => "Mostly resting.",
        Some(_) => "Working on graphics or video.",
    };
    match gpu.mem_total {
        None => format!("{doing} Shares memory with the processor."),
        Some(_) => doing.to_string(),
    }
}

pub fn disk(totals: &Totals) -> String {
    format!(
        "{} free of {}.",
        format::bytes(totals.disk_total.saturating_sub(totals.disk_used)),
        format::bytes(totals.disk_total)
    )
}

pub fn network(health: &Health) -> String {
    let answer = match (health.latency_ms, health.loss_pct) {
        (Some(ms), Some(loss)) if loss >= 0.5 => {
            format!(" It answers in {ms:.0} ms and loses {loss:.0}% of packets.")
        }
        (Some(ms), _) => format!(" It answers in {ms:.0} ms and loses nothing."),
        (None, _) => String::new(),
    };
    match health.grade {
        HealthGrade::Unknown => "The connection has not been checked yet.".to_string(),
        HealthGrade::Good => format!("Internet is good.{answer}"),
        HealthGrade::Fair => format!("Internet is fair.{answer}"),
        HealthGrade::Poor if health.latency_ms.is_none() => {
            "The internet is not answering.".to_string()
        }
        HealthGrade::Poor => format!("Internet is poor.{answer}"),
    }
}

pub fn temperature(totals: &Totals, hardware: Option<&Hardware>) -> String {
    let limit = heat_limit(hardware);
    let heat = match totals.temp_c {
        Some(t) if t < 70.0 => "Cool.",
        Some(t) if t < limit - 5.0 => "Warm.",
        Some(_) => "Hot.",
        None => "",
    };
    let fan = fan(hardware).map_or_else(String::new, |rpm| format!(" Fan at {rpm:.0} rpm."));
    let slows = totals.temp_c.map_or_else(String::new, |_| {
        format!(" Slows down only near {limit:.0} °C.")
    });
    format!("{heat}{fan}{slows}").trim().to_string()
}

pub fn battery(hardware: Option<&Hardware>, level: Option<BatteryLevel>) -> String {
    let Some(battery) = hardware.and_then(|h| h.batteries.first()) else {
        return level.map_or_else(String::new, |l| {
            let charging = if l.charging { ", charging" } else { "" };
            format!("{:.0}% charged{charging}.", l.charge_pct)
        });
    };
    let left = battery.seconds_left.map(format::duration);
    let now = match (battery.state, left) {
        (BatteryState::Discharging, Some(left)) => format!("About {left} left."),
        (BatteryState::Charging, Some(left)) => format!("About {left} until full."),
        (BatteryState::Charging, None) => "Charging.".to_string(),
        (BatteryState::Full, _) => "Full.".to_string(),
        (BatteryState::NotCharging, _) => "Plugged in, not charging.".to_string(),
        (BatteryState::Discharging | BatteryState::Unknown, _) => {
            format!("{:.0}% charged.", battery.charge_pct)
        }
    };
    match battery.health_pct {
        Some(health) => format!("{now} It still holds {health:.0}% of what it did new."),
        None => now,
    }
}

/// Under a graph split by app: who is using the most now.
pub fn leader(name: Option<(&str, String)>) -> String {
    match name {
        Some((name, value)) => format!("{name} is using the most now, {value}."),
        None => "Nothing is using it right now.".to_string(),
    }
}

/// The value one app has of a resource now, and how it reads.
pub fn app_value(app: &super::apps::AppRow, kind: CardKind, units: Units) -> (f64, String) {
    let value = match kind {
        CardKind::Memory => app.memory as f64,
        CardKind::Gpu => app.gpu.unwrap_or(0.0),
        CardKind::Disk => app.disk.unwrap_or(0.0),
        CardKind::Network => app.network.unwrap_or(0.0),
        CardKind::Cpu | CardKind::Temperature | CardKind::Battery | CardKind::Apps => app.cpu,
    };
    (value, super::series::app_unit(kind).format(value, units))
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    #[test]
    fn the_verdict_names_the_worst_thing() {
        let limits = Limits::default();
        let mut totals = fixtures::totals();
        let hardware = fixtures::hardware();
        assert!(verdict(&totals, Some(&hardware), &limits).0);
        totals.temp_c = Some(97.0);
        assert_eq!(verdict(&totals, Some(&hardware), &limits).1, "Running hot");
        totals.mem_used = totals.mem_total;
        let (good, title, _) = verdict(&totals, Some(&hardware), &limits);
        assert_eq!((good, title), (false, "Memory is nearly full"));
    }

    #[test]
    fn the_cpu_sentence_finds_the_peak_and_who_made_it() {
        let totals = fixtures::totals();
        let mut history = fixtures::history(Range::FiveMinutes);
        history.cpu = vec![Some(10.0); HISTORY_POINTS];
        history.cpu[HISTORY_POINTS - 25] = Some(64.0);
        history.end_ms = 3_600_000;
        let text = cpu(&totals, Some(&history), 0);
        assert!(
            text.starts_with("Plenty to spare. Highest was 64% at 00:59"),
            "{text}"
        );
    }

    #[test]
    fn a_machine_that_reports_little_gets_short_sentences() {
        let totals = Totals::default();
        assert_eq!(temperature(&totals, None), "");
        assert_eq!(battery(None, None), "");
        assert_eq!(gpu(None), "");
        assert_eq!(cpu(&totals, None, 0), "Plenty to spare.");
    }
}
