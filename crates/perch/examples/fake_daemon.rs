//! A stand-in for `perchd` in UI tests, for states the static `--mock` cannot show.
//! It only edits its own lists and never signals a process.
//!
//!     fake_daemon churn|many|idle-empty|learning|refuse|prefs|long|old|bare [THREADS]
//!
//! `many` has over 500 processes, for the Processes list.
//! `old` is a service from before `GetHardware`, `GetHistory` and `SetAwake`; `bare` is a
//! desktop with no battery, no GPU numbers and no sensors. THREADS is how many logical
//! CPUs it has. `Stop`, `SetConfig`, `SetAwake`, `GetHardware` and `GetHistory` calls are
//! printed, so a test can count them.
use perch_proto::*;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use zbus::{fdo, interface, object_server::SignalEmitter};

#[derive(Default)]
struct State {
    scenario: String,
    config: Config,
    calls: u64,
    stopped: HashSet<ProcId>,
    threads: usize,
    awake: Option<Awake>,
}

struct Fake(Mutex<State>);

/// Deterministic noise, so two runs look the same.
fn noise(seed: u64) -> u64 {
    let x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^ (x >> 29)
}

fn process(pid: u32, name: String, command: String, step: u64) -> Process {
    let n = noise(u64::from(pid) + step * 131);
    let base = noise(u64::from(pid)) % 700 + 20;
    Process {
        id: ProcId {
            pid,
            start: 1000 + u64::from(pid),
        },
        ppid: 1,
        name,
        command,
        cwd: Some("/home/sam/projects/shop".into()),
        user: "sam".into(),
        age: 90_000 + u64::from(pid) + step * 2,
        cpu: (n % 60) as f64 / 10.0,
        cpu_time: 40 + u64::from(pid % 900) + step,
        threads: pid % 40 + 1,
        wakeups: (n % 300) as f64,
        rss: (base + n % 90) << 20,
        swap: (base / 4) << 20,
        io: Some(ProcIo {
            read_total: base << 21,
            write_total: base << 19,
            read: (n % 9) as f64 * 40e3,
            write: (n % 5) as f64 * 9e3,
        }),
        net: Some(ProcNet {
            down_total: base << 18,
            up_total: base << 15,
            down: (n % 7) as f64 * 120e3,
            up: (n % 3) as f64 * 20e3,
        }),
        gpu: (pid % 5 == 1).then_some((n % 30) as f64 / 10.0),
    }
}

/// The same shape, ending at `now`.
fn ending_at(series: &Series, now: f64) -> Series {
    let last = series.last().copied().flatten().filter(|&v| v > 0.0);
    let scale = last.map_or(0.0, |v| now as f32 / v);
    series.iter().map(|v| v.map(|v| v * scale)).collect()
}

impl State {
    fn new_method(&self, name: &str) -> fdo::Result<()> {
        if self.scenario == "old" {
            return Err(fdo::Error::UnknownMethod(name.into()));
        }
        Ok(())
    }

    fn apps(&self) -> AppList {
        let step = self.calls;
        // Every third refresh one app leaves and another arrives.
        let first = step / 3;
        let (count, most) = match self.scenario.as_str() {
            "many" => (210, 4),
            _ => (40, 3),
        };
        let apps = (first..first + count)
            .map(|i| {
                let pid = 10_000 + i as u32 * 10;
                let name = format!("service-{i:02}");
                let processes: Vec<Process> = (0..1 + i as u32 % most)
                    .map(|k| {
                        // Containers run behind a wrapper with a name of its own.
                        let own = if k == 1 && i % 9 == 4 {
                            "conmon".to_string()
                        } else {
                            name.clone()
                        };
                        let command = format!("/opt/demo/{name} --worker {k}");
                        Process {
                            ppid: if k == 0 { 1 } else { pid },
                            ..process(pid + k, own, command, step)
                        }
                    })
                    .filter(|p| !self.stopped.contains(&p.id))
                    .map(|p| Process {
                        gpu: p.gpu.filter(|_| self.scenario != "bare"),
                        ..p
                    })
                    .collect();
                App {
                    protected: (i % 17 == 5).then(|| "system service".to_string()),
                    name,
                    processes,
                    idle_for: (i % 7 == 2).then_some(840),
                    unused: (i % 11 == 1).then_some(IdleReason::TerminalClosed),
                    ports: if i % 11 == 1 { vec![3000] } else { Vec::new() },
                }
            })
            .filter(|a| !a.processes.is_empty())
            .collect();
        AppList { apps }
    }

    /// One protected app whose command runs to many lines.
    fn long(&self) -> AppList {
        let flags: String = (0..120)
            .map(|i| format!(" --enable-feature-number-{i:03}"))
            .collect();
        let command = format!("/opt/demo/browser{flags} --last-flag");
        let processes = (0..2)
            .map(|k| Process {
                user: "a-very-long-service-account-name".into(),
                ..process(500 + k, "browser".into(), command.clone(), 0)
            })
            .collect();
        let app = App {
            name: "Browser".into(),
            protected: Some("system service".into()),
            processes,
            ..App::default()
        };
        AppList { apps: vec![app] }
    }

    fn idle(&self) -> IdleList {
        let ready = self.scenario != "learning";
        if self.scenario == "idle-empty" || !ready {
            return IdleList {
                apps: Vec::new(),
                ready,
            };
        }
        let apps = (0..6u32)
            .map(|i| {
                let pid = 40_000 + i * 10;
                let processes: Vec<Process> = (0..if i == 5 { 3 } else { 1 })
                    .map(|k| {
                        process(
                            pid + k,
                            "node".into(),
                            format!("node src/server.js --port {}", 3000 + i),
                            0,
                        )
                    })
                    .filter(|p| !self.stopped.contains(&p.id))
                    .collect();
                let reason = match i {
                    5 => IdleReason::BackgroundSession,
                    4 => IdleReason::NoWindow,
                    _ => IdleReason::TerminalClosed,
                };
                IdleApp {
                    reason,
                    idle_for: 172_800,
                    app: App {
                        name: "node".into(),
                        protected: None,
                        processes,
                        ..App::default()
                    },
                }
            })
            .filter(|i| !i.app.processes.is_empty())
            .collect();
        IdleList { apps, ready }
    }

    fn hardware(&self) -> Hardware {
        let mut hardware = fixtures::hardware();
        let n = noise(self.calls);
        hardware.cpu.threads = self.threads as u32;
        hardware.cpu.per_thread = (0..self.threads)
            .map(|i| (noise(n + i as u64) % 90) as f64)
            .collect();
        if let Some(gpu) = hardware.gpus.first_mut() {
            gpu.busy_pct = Some((n % 40) as f64);
        }
        if self.scenario == "bare" {
            hardware.batteries.clear();
            hardware.sensors.clear();
            hardware.gpus.clear();
            hardware.cpu.temp_c = None;
            hardware.drives.iter_mut().for_each(|d| d.temp_c = None);
        }
        hardware
    }

    /// The fixture's waves, for this daemon's own apps and threads.
    fn history(&self, range: Range) -> History {
        let mut history = fixtures::history(range);
        // Ending now, as the real one does.
        history.end_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let waves = std::mem::take(&mut history.threads);
        history.threads = (0..self.threads)
            .map(|i| waves[i % waves.len()].clone())
            .collect();
        let apps = std::mem::take(&mut history.apps);
        history.apps = self
            .apps()
            .apps
            .iter()
            .enumerate()
            .map(|(i, app)| {
                let shape = &apps[i % apps.len()];
                let now = |of: fn(&Process) -> f64| app.processes.iter().map(of).sum::<f64>();
                AppHistory {
                    id: app.processes[0].id,
                    name: app.name.clone(),
                    cpu: ending_at(&shape.cpu, now(|p| p.cpu)),
                    memory: ending_at(&shape.memory, now(|p| (p.rss + p.swap) as f64)),
                    gpu: ending_at(&shape.gpu, now(|p| p.gpu.unwrap_or(0.0))),
                    disk: ending_at(&shape.disk, now(|p| p.io.map_or(0.0, |v| v.read + v.write))),
                    network: ending_at(
                        &shape.network,
                        now(|p| p.net.map_or(0.0, |v| v.down + v.up)),
                    ),
                }
            })
            .collect();
        // Leading to what is read now, so that what the window adds does not jump.
        let (totals, hardware) = (self.totals(), self.hardware());
        let level = |series: &mut Series, now: f64| *series = ending_at(series, now);
        level(&mut history.cpu, totals.cpu.used);
        level(&mut history.disk_read, totals.disk_read);
        level(&mut history.disk_write, totals.disk_write);
        level(&mut history.net_down, totals.net_down);
        level(&mut history.net_up, totals.net_up);
        if let Some(busy) = hardware.gpus.iter().find_map(|g| g.busy_pct) {
            level(&mut history.gpu, busy);
        }
        for (thread, busy) in history.threads.iter_mut().zip(&hardware.cpu.per_thread) {
            level(thread, *busy);
        }
        if self.scenario == "bare" {
            history.gpu = vec![None; history.gpu.len()];
            history.battery_watts = vec![None; history.battery_watts.len()];
            history.temperatures.clear();
        }
        history
    }

    fn totals(&self) -> Totals {
        let mut totals = fixtures::totals();
        totals.awake = self.awake;
        if self.scenario == "bare" {
            totals.battery = None;
            totals.temp_c = None;
        }
        let n = noise(self.calls);
        totals.cpu.user = 6.0 + (n % 90) as f64 / 10.0;
        totals.cpu.used = totals.cpu.user + totals.cpu.system;
        totals.mem_pressure = Some((n % 30) as f64 / 10.0);
        totals.disk_read = (n % 40) as f64 * 50e3;
        totals.net_down = (n % 50) as f64 * 60e3;
        totals
    }
}

fn text(value: serde_json::Result<String>) -> fdo::Result<String> {
    value.map_err(|e| fdo::Error::Failed(e.to_string()))
}

#[interface(name = "org.perch.Monitor1")]
impl Fake {
    fn get_totals(&self) -> fdo::Result<String> {
        let mut state = self.0.lock().unwrap();
        state.calls += 1;
        text(serde_json::to_string(&state.totals()))
    }

    fn get_hardware(&self) -> fdo::Result<String> {
        let state = self.0.lock().unwrap();
        state.new_method("GetHardware")?;
        println!("GetHardware");
        text(serde_json::to_string(&state.hardware()))
    }

    fn get_history(&self, range: &str) -> fdo::Result<String> {
        let state = self.0.lock().unwrap();
        state.new_method("GetHistory")?;
        println!("GetHistory {range}");
        let range: Range = serde_json::from_value(range.into())
            .map_err(|e| fdo::Error::InvalidArgs(e.to_string()))?;
        text(serde_json::to_string(&state.history(range)))
    }

    fn set_awake(&self, request: &str) -> fdo::Result<()> {
        println!("SetAwake {request}");
        let mut state = self.0.lock().unwrap();
        state.new_method("SetAwake")?;
        let request: Option<AwakeRequest> =
            serde_json::from_str(request).map_err(|e| fdo::Error::InvalidArgs(e.to_string()))?;
        state.awake = request.map(|r| Awake {
            until: r.minutes.map(|m| 1_800_000_000 + u64::from(m) * 60),
            screen: r.screen,
        });
        Ok(())
    }

    fn get_apps(&self) -> fdo::Result<String> {
        let state = self.0.lock().unwrap();
        let apps = if state.scenario == "long" {
            state.long()
        } else {
            state.apps()
        };
        text(serde_json::to_string(&apps))
    }

    fn get_idle(&self) -> fdo::Result<String> {
        text(serde_json::to_string(&self.0.lock().unwrap().idle()))
    }

    fn stop(&self, ids: &str) -> fdo::Result<String> {
        let ids: Vec<ProcId> =
            serde_json::from_str(ids).map_err(|e| fdo::Error::InvalidArgs(e.to_string()))?;
        println!("Stop {}", serde_json::to_string(&ids).unwrap_or_default());
        let mut state = self.0.lock().unwrap();
        let refuse = state.scenario == "refuse";
        let results: Vec<StopResult> = ids
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                let outcome = match (refuse, i) {
                    (false, _) => StopOutcome::Signalled,
                    (true, 0) => StopOutcome::Protected,
                    (true, _) => StopOutcome::Failed,
                };
                if outcome == StopOutcome::Signalled {
                    state.stopped.insert(id);
                }
                StopResult { id, outcome }
            })
            .collect();
        text(serde_json::to_string(&results))
    }

    fn get_config(&self) -> fdo::Result<String> {
        text(serde_json::to_string(&self.0.lock().unwrap().config))
    }

    async fn set_config(
        &self,
        config: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let config: Config =
            serde_json::from_str(config).map_err(|e| fdo::Error::InvalidArgs(e.to_string()))?;
        let config = config.sanitized();
        let text = text(serde_json::to_string(&config))?;
        println!("SetConfig {text}");
        self.0.lock().unwrap().config = config;
        Ok(Self::config_changed(&emitter, &text).await?)
    }

    #[zbus(signal)]
    async fn config_changed(emitter: &SignalEmitter<'_>, config: &str) -> zbus::Result<()>;
}

fn main() -> zbus::Result<()> {
    let scenario = std::env::args().nth(1).unwrap_or_else(|| "churn".into());
    let threads = std::env::args()
        .nth(2)
        .and_then(|n| n.parse().ok())
        .unwrap_or(12);
    // Hand-edited values that match no preset, which Preferences must leave alone.
    let mut config = Config::default();
    if scenario == "long" {
        config.probe.enabled = false;
        config.refresh_secs = 10;
    }
    if scenario == "prefs" {
        config.refresh_secs = 10;
        config.idle.min_age_hours = 36;
        config.accent = "#123456".into();
        config.protected = vec!["db".into()];
    }
    let fake = Fake(Mutex::new(State {
        scenario,
        config,
        threads,
        ..State::default()
    }));
    let _bus = zbus::blocking::connection::Builder::session()?
        .serve_at(OBJECT_PATH, fake)?
        .name(BUS_NAME)?
        .build()?;
    loop {
        std::thread::park();
    }
}
