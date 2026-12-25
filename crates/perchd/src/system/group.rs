//! Naming processes and gathering them into apps.

use super::procfs::{Proc, Table, COMM_MAX};

pub fn base(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn argv0(p: &Proc) -> &str {
    let first = p.cmdline.first().map(String::as_str).unwrap_or("");
    // Programs that rewrite their title leave one long string.
    let first = if p.cmdline.len() == 1 {
        first.split(' ').next().unwrap_or("")
    } else {
        first
    };
    base(first)
}

fn exe_base(p: &Proc) -> &str {
    p.exe.as_deref().map(base).unwrap_or("")
}

fn truncated(name: &str) -> &str {
    let mut end = name.len().min(COMM_MAX);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// Whether the process goes by `pattern`: its `comm`, executable or first argument.
/// A trailing `*` matches any ending. Case is ignored.
pub fn is_named(p: &Proc, pattern: &str) -> bool {
    let starts = |name: &str, prefix: &str| {
        name.len() >= prefix.len()
            && name.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    };
    match pattern.strip_suffix('*') {
        Some(prefix) => [p.stat.comm.as_str(), exe_base(p), argv0(p)]
            .iter()
            .any(|n| starts(n, prefix)),
        None => {
            p.stat.comm.eq_ignore_ascii_case(truncated(pattern))
                || exe_base(p).eq_ignore_ascii_case(pattern)
                || argv0(p).eq_ignore_ascii_case(pattern)
        }
    }
}

/// `comm`, completed from the executable or command line when the kernel cut it.
fn full_name(p: &Proc) -> &str {
    let comm = p.stat.comm.as_str();
    if comm.len() < COMM_MAX {
        return comm;
    }
    [exe_base(p), argv0(p)]
        .into_iter()
        .find(|n| n.starts_with(comm))
        .unwrap_or(comm)
}

fn is_interpreter(name: &str) -> bool {
    name.starts_with("python")
        || matches!(
            name,
            "node" | "MainThread" | "java" | "bun" | "deno" | "electron"
        )
}

/// What to call one process. Interpreters are named after the script they run.
pub fn label(p: &Proc) -> String {
    let name = full_name(p);
    let args = p.cmdline.iter().skip(1);
    if name.starts_with("QtWebEngine") {
        if let Some(app) = args
            .clone()
            .find_map(|a| a.strip_prefix("--application-name="))
        {
            return app.to_owned();
        }
    }
    // A binary named after its version, such as "2.1.0", says nothing.
    if !name.is_empty()
        && name.chars().all(|c| c.is_ascii_digit() || c == '.')
        && !argv0(p).is_empty()
    {
        return argv0(p).to_owned();
    }
    if !is_interpreter(name) {
        return name.to_owned();
    }
    let runtime = if name == "MainThread" { "node" } else { name };
    if runtime.starts_with("python") {
        if let Some(module) = args.clone().skip_while(|a| *a != "-m").nth(1) {
            return module.clone();
        }
    }
    let Some(script) = args.clone().find(|a| !a.starts_with('-')) else {
        return runtime.to_owned();
    };
    let file = base(script);
    let source = [".js", ".mjs", ".cjs", ".ts", ".py"]
        .iter()
        .any(|ext| file.ends_with(ext));
    if script.contains("node_modules/.bin/") || !source {
        file.to_owned()
    } else {
        format!("{runtime} {file}")
    }
}

const PRETTY: &[(&str, &str)] = &[
    ("chrome", "Chrome"),
    ("chromium", "Chromium"),
    ("firefox", "Firefox"),
    ("msedge", "Edge"),
    ("brave", "Brave"),
    ("code", "VS Code"),
    ("teams-for-linux", "Teams"),
    ("zapzap", "ZapZap"),
    ("slack", "Slack"),
    ("gnome-shell", "GNOME Shell"),
    ("nautilus", "Files"),
    ("Xwayland", "Xwayland"),
    ("obsidian", "Obsidian"),
    ("next-server", "Next.js dev server"),
    ("tmux: server", "tmux"),
    ("tmux: client", "tmux"),
];

/// The name of the app whose root is `p`.
pub fn app_name(p: &Proc) -> String {
    let label = label(p);
    match PRETTY.iter().find(|(raw, _)| *raw == label) {
        Some((_, pretty)) => (*pretty).to_owned(),
        None => label,
    }
}

const SHELLS: &[&str] = &[
    "bash", "sh", "dash", "fish", "zsh", "sudo", "env", "timeout", "script", "npx",
];

pub fn is_shell(p: &Proc) -> bool {
    SHELLS.contains(&p.stat.comm.as_str()) || p.stat.comm.starts_with("npm exec")
}

pub const MULTIPLEXERS: &[&str] = &[
    "tmux*",
    "screen",
    "zellij",
    "dtach",
    "abduco",
    "wezterm-mux-server",
];

const TERMINALS: &[&str] = &[
    "kitty",
    "gnome-terminal-server",
    "ptyxis",
    "ptyxis-agent",
    "konsole",
    "alacritty",
    "wezterm-gui",
    "foot",
    "xterm",
    "ghostty",
    "kgx",
    "tilix",
    "terminator",
    "xfce4-terminal",
];

/// Programs that only run another one, so an app is named after what is inside them.
/// Shells are too.
const WRAPPERS: &[&str] = &[
    "conmon",
    "containerd-shim*",
    "docker-init",
    "catatonit",
    "podman-init",
    "tini",
    "tini-static",
    "dumb-init",
    "bwrap",
    "crun",
    "runc",
    "systemd-run",
    "sudo",
    "pkexec",
    "env",
    "timeout",
    "nice",
    "xvfb-run",
    "dbus-run-session",
];

/// What a wrapper starts for its own use, which never names the app.
const HELPERS: &[(&str, &str)] = &[
    ("xvfb-run", "Xvfb"),
    ("dbus-run-session", "dbus-daemon"),
    ("containerd-shim*", "pause"),
];

fn is_wrapper(p: &Proc) -> bool {
    is_shell(p) || WRAPPERS.iter().any(|n| is_named(p, n))
}

/// The program a wrapper's command line runs, or the script of a shell.
fn runs(p: &Proc) -> Option<String> {
    let shell = ["sh", "bash", "dash", "fish", "zsh"].contains(&p.stat.comm.as_str());
    let launcher = [
        "sudo",
        "pkexec",
        "env",
        "timeout",
        "nice",
        "xvfb-run",
        "dbus-run-session",
        "systemd-run",
    ]
    .into_iter()
    .find(|n| is_named(p, n));
    if !shell && launcher.is_none() {
        return None;
    }
    // A launcher that is itself a script has its interpreter in front of it.
    let own = launcher.and_then(|n| p.cmdline.iter().position(|a| base(a) == n));
    let mut args = p.cmdline.iter().skip(own.map_or(1, |i| i + 1));
    // `timeout` takes how long before what to run.
    let mut duration = launcher == Some("timeout");
    while let Some(arg) = args.next() {
        if let Some(option) = arg.strip_prefix('-') {
            // What `-c` runs is a command line of its own, not a script.
            if shell && !option.starts_with('-') && option.contains('c') {
                return None;
            }
            let takes_value = match launcher {
                Some("sudo") => ["u", "g", "U", "p", "C", "h", "r", "t"].contains(&option),
                Some("env") => ["u", "C", "S"].contains(&option),
                Some("timeout") => ["k", "s"].contains(&option),
                Some("nice") => option == "n",
                Some("xvfb-run") => ["n", "s", "f", "e", "p", "w"].contains(&option),
                Some("systemd-run") => ["u", "p", "E", "M", "H"].contains(&option),
                _ => false,
            };
            if takes_value {
                args.next();
            }
        } else if duration {
            duration = false;
        } else if shell || !arg.contains('=') {
            return Some(base(arg).to_owned()).filter(|n| !n.is_empty());
        }
    }
    None
}

/// The first real program inside the wrapper `p`, looking only at what belongs to the
/// same app. Older children come first.
fn inside(table: &Table, p: &Proc, depth: u8) -> Option<String> {
    let mut children: Vec<&Proc> = table
        .0
        .values()
        .filter(|c| c.stat.ppid == p.pid && app_root(table, c).pid != c.pid)
        .filter(|c| {
            !HELPERS
                .iter()
                .any(|(wrapper, helper)| is_named(p, wrapper) && is_named(c, helper))
        })
        .collect();
    children.sort_by_key(|c| (c.stat.start, c.pid));
    children.into_iter().find_map(|c| {
        if !is_wrapper(c) {
            return Some(app_name(c));
        }
        let deeper = (depth < 16).then(|| inside(table, c, depth + 1)).flatten();
        deeper
            .or_else(|| runs(c))
            .or_else(|| is_shell(c).then(|| app_name(c)))
    })
}

/// The name of the container this process looks after, or else the start of its id.
fn container(p: &Proc) -> Option<String> {
    let after = |flags: &[&str]| {
        let mut args = p.cmdline.iter();
        args.find(|a| flags.contains(&a.as_str()))?;
        args.next().filter(|v| !v.is_empty())
    };
    let short = |id: &String| id.chars().take(12).collect();
    if is_named(p, "conmon") {
        let name = after(&["-n", "--name"]).cloned();
        name.or_else(|| after(&["-c", "--cid"]).map(short))
    } else if is_named(p, "containerd-shim*") {
        after(&["-id"]).map(short)
    } else {
        None
    }
}

/// What the app rooted at `p` is listed as. A wrapper says nothing by itself, so it goes
/// by what it runs, and by the container when it looks after one.
pub fn shown_name(table: &Table, p: &Proc) -> String {
    if !is_wrapper(p) {
        return app_name(p);
    }
    let program = inside(table, p, 0).or_else(|| runs(p));
    let holds_a_container = is_named(p, "conmon") || is_named(p, "containerd-shim*");
    match (program, container(p)) {
        (Some(program), Some(container)) => format!("{program} ({container})"),
        (Some(program), None) => program,
        (None, Some(container)) => container,
        (None, None) if holds_a_container => "Container".to_owned(),
        (None, None) => app_name(p),
    }
}

/// What starts apps but is not part of them.
const LAUNCHERS: &[&str] = &[
    "systemd",
    "init",
    "gnome-shell",
    "gnome-session*",
    "gdm-session-worker",
    "gdm-wayland-session",
    "sshd",
    "sshd-session",
    "login",
];

pub fn is_boundary(p: &Proc) -> bool {
    p.pid <= 1
        || [LAUNCHERS, TERMINALS, MULTIPLEXERS]
            .iter()
            .any(|set| set.iter().any(|n| is_named(p, n)))
}

/// `p` followed by its ancestors, up to but not including what launched the app.
pub fn lineage<'a>(table: &'a Table, p: &'a Proc) -> impl Iterator<Item = &'a Proc> {
    let start_is_boundary = is_boundary(p);
    let up = move |c: &&'a Proc| {
        (!start_is_boundary)
            .then(|| table.parent(c))?
            .filter(|q| !is_boundary(q))
    };
    // The limit guards against a loop in a table read while processes came and went.
    std::iter::successors(Some(p), up).take(64)
}

/// The root of the app `p` belongs to: its highest ancestor that is not a shell.
pub fn app_root<'a>(table: &'a Table, p: &'a Proc) -> &'a Proc {
    lineage(table, p)
        .skip(1)
        .filter(|a| !is_shell(a))
        .last()
        .unwrap_or(p)
}

/// The highest ancestor below what launched the app, shells included.
pub fn tree_top<'a>(table: &'a Table, p: &'a Proc) -> &'a Proc {
    lineage(table, p).last().unwrap_or(p)
}

#[cfg(test)]
mod tests {
    use super::super::procfs::tests::{proc, table};
    use super::*;

    #[test]
    fn labels_name_the_script_not_the_interpreter() {
        let l = |comm: &str, args: &[&str]| label(&proc(2, 1, comm, args));
        assert_eq!(
            l("node", &["node", "--inspect", "src/server.js"]),
            "node server.js"
        );
        assert_eq!(
            l("MainThread", &["node", "/p/node_modules/.bin/vite"]),
            "vite"
        );
        assert_eq!(
            l("python3", &["python3", "-m", "http.server"]),
            "http.server"
        );
        assert_eq!(l("python3", &["/usr/bin/python3"]), "python3");
        assert_eq!(
            l("QtWebEngineProc", &["x", "--application-name=ZapZap"]),
            "ZapZap"
        );
        assert_eq!(l("2.1.0", &["/opt/tool/bin/tool"]), "tool");
        assert_eq!(
            l(
                "Isolated Web Co",
                &["/usr/lib/firefox/firefox", "-contentproc"]
            ),
            "Isolated Web Co"
        );
    }

    #[test]
    fn names_longer_than_comm_still_match() {
        let p = proc(2, 1, "gnome-keyring-d", &["/usr/bin/gnome-keyring-daemon"]);
        assert_eq!(label(&p), "gnome-keyring-daemon");
        assert!(is_named(&p, "gnome-keyring-daemon"));
        assert!(is_named(&p, "gnome-keyring*"));
        assert!(!is_named(&p, "keyring"));
        assert!(is_named(
            &proc(3, 1, "xdg-desktop-por", &[]),
            "xdg-desktop-portal"
        ));
    }

    #[test]
    fn apps_start_below_the_terminal_and_skip_shells() {
        let t = table([
            proc(1, 0, "systemd", &[]),
            proc(10, 1, "tmux: server", &["tmux"]),
            proc(11, 10, "fish", &[]),
            proc(12, 11, "bash", &[]),
            proc(13, 12, "node", &["node", "a.js"]),
            proc(14, 13, "esbuild", &[]),
        ]);
        let root = |pid| app_root(&t, &t.0[&pid]).pid;
        assert_eq!(
            (root(14), root(13), root(12), root(11), root(10)),
            (13, 13, 12, 11, 10)
        );
        assert_eq!(tree_top(&t, &t.0[&14]).pid, 11);
    }

    /// `systemd` runs `conmon`, which runs an init, a shell and the program.
    fn containers() -> Table {
        let conmon = |pid, args: &[&str]| proc(pid, 1, "conmon", args);
        let cid = "0123456789abcdef0123";
        table([
            proc(1, 0, "systemd", &[]),
            conmon(10, &["/usr/bin/conmon", "-c", cid, "-n", "shop-db"]),
            proc(
                11,
                10,
                "podman-init",
                &["/run/podman-init", "--", "docker-entrypoint.sh"],
            ),
            proc(12, 11, "postgres", &["postgres"]),
            proc(13, 12, "postgres", &["postgres: writer"]),
            conmon(20, &["/usr/bin/conmon", "-c", cid, "-n", "shop-cache"]),
            proc(21, 20, "podman-init", &["/run/podman-init", "--", "sh"]),
            proc(22, 21, "sh", &["sh", "-c", "cargo test"]),
            proc(
                23,
                22,
                "dbus-run-sessio",
                &["dbus-run-session", "--", "cargo", "test"],
            ),
            proc(24, 23, "dbus-daemon", &["dbus-daemon", "--session"]),
            proc(25, 23, "cargo", &["cargo", "test"]),
            conmon(30, &["/usr/bin/conmon", "-c", cid]),
            proc(31, 30, "sh", &["sh"]),
            conmon(40, &["/usr/bin/conmon"]),
            proc(
                50,
                1,
                "containerd-shim",
                &[
                    "/usr/bin/containerd-shim-runc-v2",
                    "-namespace",
                    "moby",
                    "-id",
                    cid,
                ],
            ),
            proc(51, 50, "nginx", &["nginx: master process nginx"]),
        ])
    }

    #[test]
    fn a_container_is_named_after_its_program_and_itself() {
        let t = containers();
        let name = |pid| shown_name(&t, &t.0[&pid]);
        assert_eq!(name(10), "postgres (shop-db)");
        assert_eq!(name(20), "cargo (shop-cache)");
        assert_eq!(name(30), "sh (0123456789ab)");
        assert_eq!(name(40), "Container");
        assert_eq!(name(50), "nginx (0123456789ab)");
        // Grouping is as it was: everything inside still belongs to conmon.
        assert_eq!(app_root(&t, &t.0[&25]).pid, 20);
        // The rows inside keep their own names.
        assert_eq!(
            (label(&t.0[&10]), label(&t.0[&22])),
            ("conmon".into(), "sh".into())
        );
    }

    #[test]
    fn other_wrappers_go_by_what_they_run() {
        let t = table([
            proc(1, 0, "systemd", &[]),
            proc(5, 1, "kitty", &["kitty"]),
            proc(6, 5, "fish", &["-fish"]),
            proc(10, 6, "bash", &["bash", "-e", "scripts/build.sh", "ubuntu"]),
            proc(11, 10, "cargo", &["cargo", "build"]),
            proc(
                20,
                6,
                "timeout",
                &["timeout", "-k", "5", "600", "cargo", "test"],
            ),
            proc(
                30,
                6,
                "sudo",
                &["sudo", "-u", "nobody", "LANG=C", "/usr/bin/apt", "update"],
            ),
            proc(
                40,
                1,
                "xvfb-run",
                &["/bin/sh", "/usr/bin/xvfb-run", "-a", "app-under-test"],
            ),
            proc(41, 40, "Xvfb", &["Xvfb", ":99"]),
            proc(42, 40, "app-under-test", &["app-under-test"]),
            proc(50, 1, "bwrap", &["bwrap", "--args", "41", "--", "zapzap"]),
            proc(51, 50, "bwrap", &["bwrap", "--args", "41", "--", "zapzap"]),
            proc(52, 51, "zapzap", &["zapzap"]),
            proc(60, 6, "nice", &["nice", "-n", "10", "make"]),
        ]);
        let name = |pid| shown_name(&t, &t.0[&pid]);
        assert_eq!(name(6), "fish");
        assert_eq!(name(10), "build.sh");
        assert_eq!(name(11), "cargo");
        assert_eq!(name(20), "cargo");
        assert_eq!(name(30), "apt");
        assert_eq!(name(40), "app-under-test");
        assert_eq!(name(50), "ZapZap");
        assert_eq!(name(60), "make");
    }
}
