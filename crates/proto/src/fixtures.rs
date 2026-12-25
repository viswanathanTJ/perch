//! Neutral sample data behind `perchd --mock`, for UI work and screenshots.
use crate::*;

const MB: u64 = 1 << 20;
const GB: u64 = 1 << 30;

pub fn totals() -> Totals {
    Totals {
        cpu: CpuTotals {
            used: 12.0,
            user: 8.0,
            system: 4.0,
            cores: 12,
            load: [1.2, 1.0, 0.9],
        },
        mem_total: 14 * GB,
        mem_used: 8 * GB,
        mem_cached: 4 * GB,
        mem_pressure: Some(0.4),
        swap_total: 11 * GB,
        swap_used: 2 * GB,
        disk_total: 466 * GB,
        disk_used: 284 * GB,
        disk_read: 1.2e6,
        disk_write: 344e3,
        disk_read_total: 90 * GB,
        disk_write_total: 60 * GB,
        net_down: 2.1e6,
        net_up: 310e3,
        net_down_total: 6 * GB,
        net_up_total: GB,
        health: Health {
            grade: HealthGrade::Good,
            latency_ms: Some(24.0),
            jitter_ms: Some(4.0),
            loss_pct: Some(0.0),
            dns_ms: Some(18.0),
            route: Some(Route {
                interface: "wlan0".into(),
                vpn: false,
            }),
            wifi: Some(Wifi {
                ssid: "Home".into(),
                signal_pct: 82,
            }),
        },
        temp_c: Some(52.0),
        battery: Some(BatteryLevel {
            charge_pct: 85.0,
            charging: false,
            watts: Some(9.4),
        }),
        awake: None,
    }
}

fn process(pid: u32, name: &str, command: &str, rss_mb: u64, swap_mb: u64, cpu: f64) -> Process {
    Process {
        id: ProcId {
            pid,
            start: 1000 + u64::from(pid),
        },
        ppid: 1,
        name: name.into(),
        command: command.into(),
        cwd: Some("/home/sam/projects/shop".into()),
        user: "sam".into(),
        age: 180_000,
        cpu,
        cpu_time: 420,
        threads: 12,
        wakeups: 3.0,
        rss: rss_mb * MB,
        swap: swap_mb * MB,
        io: Some(ProcIo {
            read_total: 300 * MB,
            write_total: 80 * MB,
            read: 12e3,
            write: 4e3,
        }),
        net: Some(ProcNet {
            down_total: 40 * MB,
            up_total: 6 * MB,
            down: cpu * 1e5,
            up: cpu * 1e4,
        }),
        gpu: (cpu > 2.0).then_some(cpu / 2.0),
    }
}

pub fn apps() -> AppList {
    let app = |name: &str, protected: Option<&str>, processes| App {
        name: name.into(),
        protected: protected.map(Into::into),
        idle_for: name.starts_with("node").then_some(172_800),
        unused: name
            .starts_with("node")
            .then_some(IdleReason::TerminalClosed),
        ports: if name == "node server.js" {
            vec![3000]
        } else {
            vec![]
        },
        processes,
    };
    let mut shell = process(2100, "gnome-shell", "/usr/bin/gnome-shell", 410, 60, 2.4);
    shell.io = None;
    AppList {
        apps: vec![
            app(
                "Firefox",
                None,
                vec![
                    process(3000, "firefox", "/usr/lib/firefox/firefox", 900, 120, 4.1),
                    process(
                        3001,
                        "Web Content",
                        "/usr/lib/firefox/firefox -contentproc",
                        620,
                        90,
                        2.0,
                    ),
                    process(
                        3002,
                        "Web Content",
                        "/usr/lib/firefox/firefox -contentproc",
                        310,
                        40,
                        0.3,
                    ),
                ],
            ),
            app("GNOME Shell", Some("part of the desktop"), vec![shell]),
            app(
                "VS Code",
                None,
                vec![process(4000, "code", "/usr/share/code/code", 700, 200, 1.1)],
            ),
            app(
                "node server.js",
                None,
                vec![process(5000, "node", "node src/server.js", 70, 104, 0.0)],
            ),
            app(
                "node worker.js",
                None,
                vec![process(5100, "node", "node src/worker.js", 60, 96, 0.0)],
            ),
        ],
    }
}

pub fn net_apps() -> NetApps {
    NetApps {
        apps: vec![
            NetApp {
                name: "Firefox".into(),
                down: 1.8e6,
                up: 96e3,
            },
            NetApp {
                name: "VS Code".into(),
                down: 240e3,
                up: 180e3,
            },
        ],
    }
}

pub fn idle() -> IdleList {
    let list = apps()
        .apps
        .into_iter()
        .filter(|a| a.name.starts_with("node"));
    IdleList {
        apps: list
            .map(|app| IdleApp {
                reason: IdleReason::TerminalClosed,
                idle_for: 172_800,
                app,
            })
            .collect(),
        ready: true,
    }
}

/// A laptop that reports everything.
pub fn hardware() -> Hardware {
    Hardware {
        system: SystemInfo {
            hostname: "laptop".into(),
            model: Some("Example Book 14".into()),
            os: "Ubuntu 26.04 LTS".into(),
            kernel: "7.0.0-56-generic".into(),
            uptime: 180_000,
        },
        cpu: CpuInfo {
            model: Some("Example Core i5".into()),
            architecture: "x86_64".into(),
            sockets: Some(1),
            cores: Some(10),
            threads: 12,
            per_thread: (0..12).map(|i| f64::from(i * 7 % 40)).collect(),
            mhz: Some(1400.0),
            max_mhz: Some(4700.0),
            temp_c: Some(52.0),
            l3_cache: Some(12 * MB),
            virtualization: Some("VT-x".into()),
        },
        memory: MemoryInfo {
            slots_used: Some(1),
            slots_total: Some(2),
            speed_mts: Some(5200),
            form_factor: Some("SODIMM".into()),
            kind: Some("DDR5".into()),
            type_detail: Some("Synchronous".into()),
        },
        gpus: vec![Gpu {
            name: "Example UHD Graphics".into(),
            driver: Some("i915".into()),
            busy_pct: Some(4.0),
            own_only: true,
            mhz: Some(300.0),
            max_mhz: Some(1250.0),
            mem_used: Some(480 * MB),
            engines: vec![
                GpuEngine {
                    kind: EngineKind::Render,
                    busy_pct: 4.0,
                },
                GpuEngine {
                    kind: EngineKind::Video,
                    busy_pct: 0.0,
                },
            ],
            ..Gpu::default()
        }],
        drives: vec![Drive {
            name: "nvme0n1".into(),
            model: Some("Example NVMe 512GB".into()),
            kind: DriveKind::Nvme,
            size: 477 * GB,
            removable: false,
            read: 1.2e6,
            write: 344e3,
            read_total: 90 * GB,
            write_total: 60 * GB,
            busy_pct: 3.0,
            temp_c: Some(41.0),
        }],
        filesystems: vec![
            Filesystem {
                mount: "/".into(),
                kind: "ext4".into(),
                total: 464 * GB,
                used: 283 * GB,
            },
            Filesystem {
                mount: "/boot".into(),
                kind: "ext4".into(),
                total: 2 * GB,
                used: GB,
            },
        ],
        links: vec![
            Link {
                name: "wlan0".into(),
                kind: LinkKind::Wifi,
                up: true,
                down_rate: 2.1e6,
                up_rate: 310e3,
                down_total: 6 * GB,
                up_total: GB,
                speed_mbps: Some(866),
                addresses: vec!["192.0.2.10".into()],
                mac: Some("02:00:00:00:00:01".into()),
            },
            Link {
                name: "enp1s0".into(),
                kind: LinkKind::Ethernet,
                up: false,
                down_rate: 0.0,
                up_rate: 0.0,
                down_total: 0,
                up_total: 0,
                speed_mbps: None,
                addresses: vec![],
                mac: Some("02:00:00:00:00:02".into()),
            },
        ],
        batteries: vec![Battery {
            name: "BAT0".into(),
            state: BatteryState::Discharging,
            charge_pct: 85.0,
            health_pct: Some(89.0),
            cycles: Some(392),
            watts: Some(9.4),
            seconds_left: Some(14_400),
            full_wh: Some(40.3),
            design_wh: Some(45.1),
            volts: Some(12.6),
            technology: Some("Li-poly".into()),
            maker: Some("Example".into()),
            model: Some("EX45".into()),
            temp_c: Some(31.0),
        }],
        sensors: vec![
            Sensor {
                label: "Processor".into(),
                kind: SensorKind::Temperature,
                value: 52.0,
                limit: Some(100.0),
            },
            Sensor {
                label: "Fan".into(),
                kind: SensorKind::Fan,
                value: 2400.0,
                limit: None,
            },
        ],
    }
}

/// Gentle waves that end at the values of `totals` and `apps`.
pub fn history(range: Range) -> History {
    let wave = |now: f64, seed: usize| -> Series {
        (0..HISTORY_POINTS)
            .map(|i| {
                let turn = (HISTORY_POINTS - 1 - i) as f64 / (5 + seed % 7) as f64;
                Some((now * (1.0 + 0.3 * turn.sin())) as f32)
            })
            .collect()
    };
    let t = totals();
    let app = |(i, app): (usize, App)| {
        let sum = |of: fn(&Process) -> f64| app.processes.iter().map(of).sum::<f64>();
        AppHistory {
            id: app.processes[0].id,
            cpu: wave(sum(|p| p.cpu), i),
            memory: wave(sum(|p| (p.rss + p.swap) as f64), i),
            gpu: wave(sum(|p| p.gpu.unwrap_or(0.0)), i),
            disk: wave(sum(|p| p.io.map_or(0.0, |io| io.read + io.write)), i),
            network: wave(sum(|p| p.net.map_or(0.0, |net| net.down + net.up)), i),
            name: app.name,
        }
    };
    let hardware = hardware();
    let temperatures = hardware
        .sensors
        .iter()
        .filter(|s| s.kind == SensorKind::Temperature)
        .map(|s| SensorHistory {
            label: s.label.clone(),
            values: wave(s.value, 1),
        });
    History {
        range,
        end_ms: 1_800_000_000_000,
        cpu: wave(t.cpu.used, 0),
        threads: (hardware.cpu.per_thread.iter().enumerate())
            .map(|(i, &v)| wave(v, i))
            .collect(),
        mem_used: wave(t.mem_used as f64, 1),
        mem_cached: wave(t.mem_cached as f64, 2),
        gpu: wave(4.0, 3),
        disk_read: wave(t.disk_read, 4),
        disk_write: wave(t.disk_write, 5),
        net_down: wave(t.net_down, 6),
        net_up: wave(t.net_up, 0),
        battery_watts: wave(9.4, 2),
        temperatures: temperatures.collect(),
        apps: apps().apps.into_iter().enumerate().map(app).collect(),
    }
}
