//! The real backend.

mod awake;
mod config;
mod graph;
mod group;
mod hardware;
mod health;
mod history;
mod idle;
mod netlink;
mod procfs;
mod protect;
mod real_memory;
mod scan;
mod stop;
mod totals;

use crate::backend::Backend;
use perch_proto::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub use config::purge;

/// How long after a call for details they go on being read at every refresh.
const WATCHED_MS: u64 = 30_000;

pub struct System {
    sampler: Mutex<totals::Sampler>,
    store: Mutex<config::Store>,
    scanner: Mutex<scan::Scanner>,
    watch: Mutex<idle::Watch>,
    hardware: Mutex<hardware::Sampler>,
    live: Mutex<hardware::Live>,
    /// Who holds a graphics card, as the last look through the open files found.
    holders: Arc<Mutex<hardware::gpu::Holders>>,
    history: Arc<Mutex<history::Recorder>>,
    awake: awake::Keeper,
    health: Arc<Mutex<Health>>,
    /// The health thread and the settings it was last given.
    probe: Mutex<Option<(health::Settings, Sender<health::Settings>)>>,
    /// Set when something large was freed, so the refresh can return it to the system.
    trim: AtomicBool,
    /// When a client last asked for apps, hardware or history, as `boot_ms`; 0 for never.
    asked: AtomicU64,
}

impl System {
    pub fn new() -> System {
        let mut sampler = totals::Sampler::new();
        // A first reading now, so the first answer already has a CPU figure.
        sampler.sample();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let path = config::config_dir().map(|d| d.join("config.toml"));
        let history = Arc::default();
        let holders = Arc::default();
        System {
            sampler: Mutex::new(sampler),
            store: Mutex::new(config::Store::load(path)),
            scanner: Mutex::new(scan::Scanner::new(
                Arc::clone(&history),
                Arc::clone(&holders),
            )),
            watch: Mutex::default(),
            hardware: Mutex::default(),
            live: Mutex::default(),
            holders,
            history,
            awake: awake::Keeper::default(),
            health: Arc::default(),
            probe: Mutex::new(None),
            trim: AtomicBool::new(false),
            asked: AtomicU64::new(0),
        }
    }

    /// Notes that someone is looking.
    fn asked(&self) {
        self.asked.store(history::boot_ms(), Relaxed);
    }

    fn watched(&self) -> bool {
        let at = self.asked.load(Relaxed);
        at != 0 && history::boot_ms().saturating_sub(at) < WATCHED_MS
    }

    fn snapshot(&self) -> Arc<scan::Snapshot> {
        self.asked();
        self.trim.store(true, Relaxed);
        self.scanner.lock().unwrap().snapshot()
    }
}

/// glibc keeps freed memory unless asked to give it back.
fn return_memory() {
    #[cfg(target_env = "gnu")]
    // SAFETY: malloc_trim only releases free heap pages.
    unsafe {
        libc::malloc_trim(0);
    }
}

impl System {
    fn settings(&self) -> health::Settings {
        let config = self.config();
        health::Settings {
            probe: config.probe,
            latency_ms: config.limits.latency_ms,
        }
    }

    fn update_probe(&self) {
        let settings = self.settings();
        if let Some((sent, sender)) = self.probe.lock().unwrap().as_mut() {
            if *sent != settings && sender.send(settings.clone()).is_ok() {
                *sent = settings;
            }
        }
    }

    /// The sparse CPU history behind the idle rule.
    fn sample_history(&self) {
        let now = Instant::now();
        if !self.watch.lock().unwrap().sample_due(now) {
            return;
        }
        // Gathered outside the lock: the tray query talks to other programs.
        let ticks = idle::cpu_ticks(protect::Me::current().uid);
        let tray = idle::tray_pids();
        let machine = scan::Machine::current();
        let busy = self.config().idle.max_cpu / 100.0 * machine.hz;
        self.watch.lock().unwrap().record(now, ticks, tray, busy);
    }

    /// Adds this refresh to the graphs, and the temperature and battery to `totals`.
    fn record(&self, totals: &mut Totals, threads: Vec<f64>) {
        let watched = self.watched();
        let live = self.live.lock().unwrap().read(&self.holders, watched);
        totals.temp_c = live.temp_c;
        totals.battery = live.battery;
        let sample = history::Sample {
            cpu: totals.cpu.used as f32,
            threads: threads.into_iter().map(|t| t as f32).collect(),
            mem_used: totals.mem_used as f32,
            mem_cached: totals.mem_cached as f32,
            gpu: live.gpu_pct.map(|v| v as f32),
            disk_read: totals.disk_read as f32,
            disk_write: totals.disk_write as f32,
            net_down: totals.net_down as f32,
            net_up: totals.net_up as f32,
            battery_watts: live.battery_watts.map(|v| v as f32),
            temperatures: live
                .temperatures
                .into_iter()
                .map(|(label, value)| (label, value as f32))
                .collect(),
        };
        let expected = u64::from(self.config().refresh_secs) * 1000;
        let now = history::boot_ms();
        let apps_due = {
            let mut history = self.history.lock().unwrap();
            // Not on the first refresh, which the bus name waits for.
            let due = !history.is_empty() && history.apps_due(now);
            history.record(now, expected, &sample);
            due
        };
        // Nobody has scanned for a while. A scan in progress records itself.
        if apps_due {
            if let Ok(mut scanner) = self.scanner.try_lock() {
                scanner.sample(watched);
                self.trim.store(true, Relaxed);
            }
        }
    }

    /// The trees that look left behind, for both the Idle list and the apps.
    fn judged(&self, snapshot: &scan::Snapshot, config: &Config) -> Vec<idle::Finding> {
        let autostart = idle::autostart_ids();
        let watch = self.watch.lock().unwrap();
        let world = idle::World {
            table: &snapshot.table,
            now: Instant::now(),
            uptime: scan::uptime(),
            hz: scan::Machine::current().hz,
            me: protect::Me::current(),
            ptys_held: &idle::ptys_held,
            graphical: &idle::graphical,
            autostart: &autostart,
        };
        idle::judge(&watch, &world, &config.idle, &config.protected)
    }
}

impl Backend for System {
    fn start(&self) {
        let settings = self.settings();
        let sender = health::spawn(settings.clone(), self.health.clone());
        *self.probe.lock().unwrap() = Some((settings, sender));
    }

    fn totals(&self) -> Totals {
        if self.store.lock().unwrap().reload() {
            self.update_probe();
        }
        self.sample_history();
        // Never waits on a scan in progress.
        if self.scanner.try_lock().is_ok_and(|mut s| s.expire()) {
            self.trim.store(true, Relaxed);
        }
        if self.hardware.try_lock().is_ok_and(|mut h| h.expire()) {
            self.trim.store(true, Relaxed);
        }
        let (mut totals, threads) = {
            let mut sampler = self.sampler.lock().unwrap();
            (sampler.sample(), sampler.threads.clone())
        };
        totals.health = self.health.lock().unwrap().clone();
        totals.awake = self.awake.status();
        self.record(&mut totals, threads);
        if self.trim.swap(false, Relaxed) {
            return_memory();
        }
        totals
    }

    fn apps(&self) -> AppList {
        let config = self.config();
        let snapshot = self.snapshot();
        let findings = self.judged(&snapshot, &config);
        let mut list = scan::apps(&snapshot, &config.protected);
        // `max_cpu` is a share of one core.
        let busy = config.idle.max_cpu / scan::Machine::current().cores;
        let watch = self.watch.lock().unwrap();
        idle::mark(&mut list.apps, &findings, &watch, Instant::now(), busy);
        list
    }

    fn net_apps(&self) -> NetApps {
        scan::net_apps(&self.snapshot())
    }

    fn hardware(&self) -> Hardware {
        self.asked();
        self.trim.store(true, Relaxed);
        self.hardware.lock().unwrap().read(&self.holders)
    }

    fn history(&self, range: Range) -> serde_json::Result<String> {
        self.asked();
        self.trim.store(true, Relaxed);
        let end_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        // The reply is the largest thing built here: make room for it first.
        return_memory();
        let history = self.history.lock().unwrap();
        history.json(range, history::boot_ms(), end_ms)
    }

    fn idle(&self) -> IdleList {
        let config = self.config();
        if !self.watch.lock().unwrap().ready(Instant::now()) {
            return IdleList::default();
        }
        let snapshot = self.snapshot();
        let findings = self.judged(&snapshot, &config);
        let mut apps: Vec<IdleApp> = findings
            .into_iter()
            .filter_map(|finding| {
                let members: Vec<_> = finding
                    .members
                    .iter()
                    .filter_map(|&pid| snapshot.table.get(pid))
                    .collect();
                // Named after what the leftover shell runs, not the shell.
                let head = members.iter().find(|p| {
                    group::app_root(&snapshot.table, p).pid == p.pid && !group::is_shell(p)
                });
                let name = group::shown_name(&snapshot.table, head.or(members.first())?);
                let app = scan::app(&snapshot, name, &members, &config.protected);
                Some(IdleApp {
                    reason: finding.reason,
                    idle_for: finding.idle_for,
                    app,
                })
            })
            .collect();
        apps.sort_by_key(|i| {
            std::cmp::Reverse(i.app.processes.iter().map(|p| p.rss + p.swap).sum::<u64>())
        });
        IdleList { apps, ready: true }
    }

    fn stop(&self, ids: &[ProcId]) -> Vec<StopResult> {
        let log = config::state_dir().map(|d| d.join("actions.log"));
        stop::stop(ids, &self.config().protected, log.as_deref())
    }

    fn config(&self) -> Config {
        self.store.lock().unwrap().config.clone()
    }

    fn set_config(&self, config: Config) -> Result<(), String> {
        self.store.lock().unwrap().save(config)?;
        self.update_probe();
        Ok(())
    }

    fn set_awake(&self, request: Option<AwakeRequest>) -> Result<(), String> {
        self.awake.set(request)
    }

    fn set_windows(&self, pids: Vec<u32>) {
        self.watch.lock().unwrap().set_windows(Instant::now(), pids);
    }
}
