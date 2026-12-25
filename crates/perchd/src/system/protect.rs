//! What Stop refuses. Built-in names cover what a session cannot lose.

use super::group::{app_name, is_named, lineage, shown_name};
use super::procfs::{Proc, Table};

const DESKTOP: &str = "part of the desktop";
const SERVICE: &str = "session service";

const BUILT_IN: &[(&str, &[&str])] = &[
    (
        DESKTOP,
        &[
            "gnome-shell*",
            "mutter*",
            "Xwayland",
            "Xorg",
            "gnome-session*",
            "gdm*",
            "gnome-settings-daemon",
            "gsd-*",
        ],
    ),
    (
        SERVICE,
        &[
            "systemd",
            "(sd-pam)",
            "dbus-daemon",
            "dbus-broker*",
            "dconf-service",
            "gvfsd*",
            "gvfs-*",
            "at-spi*",
            "evolution-source-registry",
            "evolution-calendar-factory",
            "evolution-addressbook-factory",
            "goa-daemon",
            "goa-identity-service",
            "localsearch*",
            "tracker-miner*",
            "snapd-desktop-integration",
            "sshd",
            "sshd-session",
            "perchd",
            "polkitd",
            "polkit-*",
            "NetworkManager",
            "wpa_supplicant",
        ],
    ),
    ("audio", &["pipewire*", "wireplumber", "pulseaudio"]),
    (
        "desktop portal",
        &[
            "xdg-desktop-portal*",
            "xdg-document-portal",
            "xdg-permission-store",
            "flatpak-portal",
            "flatpak-session-helper",
        ],
    ),
    (
        "keyring",
        &[
            "gnome-keyring*",
            "gcr-ssh-agent",
            "ssh-agent",
            "gpg-agent",
            "scdaemon",
            "kwalletd*",
            "keepassxc",
            "p11-kit*",
        ],
    ),
    ("input method", &["ibus*", "fcitx*"]),
    (
        "VPN client",
        &[
            "openvpn",
            "openconnect",
            "openfortivpn",
            "nm-openvpn-service",
            "tailscale",
            "tailscaled",
            "charon",
            "zstunnel",
            "zsaservice",
            "zstray",
            "zsupdater",
            "zscaler*",
            "vpnagentd",
            "vpnui",
            "PanGPA",
            "PanGPS",
            "PanGPUI",
            "globalprotect*",
            "forticlient*",
            "fortivpn",
            "warp-svc",
            "warp-taskbar",
            "nordvpn*",
            "protonvpn*",
            "proton-vpn*",
            "mullvad*",
            "netbird*",
            "zerotier-one",
        ],
    ),
    (
        "security software",
        &[
            "esets*",
            "eraagent",
            "eset*",
            "wapd",
            "falcon*",
            "clamd",
            "freshclam",
            "clamonacc",
            "mdatp",
            "wdavdaemon",
            "sentinelone*",
            "sentinelagent",
            "cbagentd",
            "cbdaemon",
            "sophos*",
            "savd",
            "qualys*",
            "osqueryd",
            "taniumclient",
            "ir_agent",
            "kesl*",
            "cylancesvc",
        ],
    ),
];

const INSTALL_DIRS: &[(&str, &str)] = &[
    ("/snap/snapd-desktop-integration/", SERVICE),
    ("/opt/zscaler/", "VPN client"),
    ("/opt/cisco/", "VPN client"),
    ("/opt/paloaltonetworks/", "VPN client"),
    ("/opt/forticlient/", "VPN client"),
    ("/opt/eset/", "security software"),
    ("/opt/CrowdStrike/", "security software"),
    ("/opt/sentinelone/", "security software"),
    ("/opt/microsoft/mdatp/", "security software"),
    ("/opt/qualys/", "security software"),
    ("/opt/sophos", "security software"),
    ("/opt/McAfee/", "security software"),
    ("/opt/Tanium/", "security software"),
];

/// GNOME runs its own services as units; apps and terminals are scopes. The shell's
/// unit is left out: apps started by an extension stay in it, and the shell and its
/// helpers are known by name.
fn is_session_unit(cgroup: &str) -> bool {
    let unit = cgroup.rsplit('/').next().unwrap_or("");
    unit.ends_with(".service")
        && !unit.starts_with("org.gnome.Shell@")
        && (cgroup.contains("/session.slice/")
            || unit.starts_with("org.gnome.")
            || unit.starts_with("gnome-"))
}

/// Why this one process, by itself, must not be stopped.
fn own_reason(table: &Table, p: &Proc, user: &[String]) -> Option<&'static str> {
    if !user.is_empty() {
        // The name an app is listed under counts too: it is what the user will type.
        let names = [app_name(p), shown_name(table, p)];
        let listed = |n: &String| is_named(p, n) || names.iter().any(|x| x.eq_ignore_ascii_case(n));
        if user.iter().any(listed) {
            return Some("on your protected list");
        }
    }
    if let Some((reason, _)) = BUILT_IN
        .iter()
        .find(|(_, names)| names.iter().any(|n| is_named(p, n)))
    {
        return Some(reason);
    }
    let installed = |dir: &str| {
        [p.exe.as_deref(), p.cmdline.first().map(String::as_str)]
            .iter()
            .flatten()
            .any(|path| path.starts_with(dir))
    };
    if let Some((_, reason)) = INSTALL_DIRS.iter().find(|(dir, _)| installed(dir)) {
        return Some(reason);
    }
    // Desktop icons and the like. Only the helper itself: a shell that merely mentions
    // the path would otherwise protect everything run from it.
    let extension_script =
        |a: &String| a.starts_with('/') && a.contains("/gnome-shell/extensions/");
    if is_named(p, "gjs*") && p.cmdline.iter().any(extension_script) {
        return Some(DESKTOP);
    }
    is_session_unit(&p.cgroup).then_some(SERVICE)
}

/// Who is asking, so Perch never stops itself or what runs it.
#[derive(Debug, Clone, Copy)]
pub struct Me {
    pub pid: u32,
    pub uid: u32,
}

impl Me {
    pub fn current() -> Me {
        // SAFETY: getuid cannot fail.
        Me {
            pid: std::process::id(),
            uid: unsafe { libc::getuid() },
        }
    }

    fn descends_from(&self, table: &Table, pid: u32) -> bool {
        let up = |p: &&Proc| table.parent(p);
        std::iter::successors(table.get(self.pid), up)
            .take(64)
            .any(|a| a.pid == pid)
    }
}

/// Why Stop is refused for `p`, or `None`. A child of a protected app is protected too.
pub fn refusal(table: &Table, p: &Proc, me: Me, user: &[String]) -> Option<&'static str> {
    if p.pid <= 1 {
        return Some("system process");
    }
    if p.uid != me.uid || p.euid != me.uid {
        return Some("belongs to another user");
    }
    // In a container, PID 2 is an ordinary process.
    let kernel = |pid| pid == 2 && table.get(pid).is_some_and(|k| k.stat.comm == "kthreadd");
    if kernel(p.pid) || kernel(p.stat.ppid) {
        return Some("kernel thread");
    }
    if me.descends_from(table, p.pid) {
        return Some("Perch is running inside it");
    }
    if p.cmdline.is_empty() && p.exe.is_none() {
        return Some("cannot be identified");
    }
    lineage(table, p).find_map(|a| own_reason(table, a, user))
}

#[cfg(test)]
mod tests {
    use super::super::procfs::tests::{proc, table};
    use super::*;

    const ME: Me = Me {
        pid: 900,
        uid: 1000,
    };

    fn desktop() -> Table {
        let unit = |mut p: Proc, cgroup: &str| {
            p.cgroup = cgroup.into();
            p
        };
        let mut other = proc(60, 1, "nginx", &["nginx"]);
        (other.uid, other.euid) = (33, 33);
        let mut eset = proc(70, 20, "agent", &["agent"]);
        eset.exe = Some("/opt/eset/eea/bin/agent".into());
        table([
            proc(1, 0, "systemd", &["/sbin/init"]),
            proc(20, 1, "systemd", &["/usr/lib/systemd/systemd", "--user"]),
            proc(30, 20, "gnome-shell", &["/usr/bin/gnome-shell"]),
            proc(31, 30, "my-editor", &["my-editor"]),
            proc(32, 31, "helper", &["helper"]),
            proc(
                40,
                20,
                "xdg-desktop-por",
                &["/usr/libexec/xdg-desktop-portal-gnome"],
            ),
            unit(
                proc(50, 20, "python3", &["python3", "wsdd"]),
                "/user.slice/a/session.slice/gvfs-daemon.service",
            ),
            unit(
                proc(51, 20, "fish", &["fish"]),
                "/user.slice/a/session.slice/tmux-spawn-1.scope",
            ),
            unit(
                proc(52, 20, "node", &["node", "a.js"]),
                "/user.slice/a/app.slice/my-app.service",
            ),
            other,
            eset,
            proc(800, 20, "bash", &["bash"]),
            proc(900, 800, "perchd", &["perchd"]),
        ])
    }

    fn why(pid: u32, user: &[&str]) -> Option<&'static str> {
        let t = desktop();
        let user: Vec<String> = user.iter().map(|s| s.to_string()).collect();
        refusal(&t, &t.0[&pid], ME, &user)
    }

    #[test]
    fn built_in_protection() {
        assert_eq!(why(1, &[]), Some("system process"));
        assert_eq!(why(30, &[]), Some(DESKTOP));
        assert_eq!(why(40, &[]), Some("desktop portal"));
        assert_eq!(why(50, &[]), Some(SERVICE));
        assert_eq!(why(60, &[]), Some("belongs to another user"));
        assert_eq!(why(70, &[]), Some("security software"));
        assert_eq!(why(800, &[]), Some("Perch is running inside it"));
        assert_eq!(why(900, &[]), Some("Perch is running inside it"));
    }

    #[test]
    fn what_the_shell_launched_is_not_the_desktop() {
        assert_eq!(why(31, &[]), None);
        assert_eq!(why(51, &[]), None);
        assert_eq!(why(52, &[]), None);
    }

    #[test]
    fn only_the_extension_helper_is_desktop_not_whoever_mentions_it() {
        let script = "/usr/share/gnome-shell/extensions/ding@x/app/ding.js";
        let mention = format!("rg x {script}");
        let t = table([
            proc(1, 0, "systemd", &["init"]),
            proc(10, 1, "gjs", &["gjs", "-m", script]),
            proc(11, 1, "bash", &["bash", "-c", &mention]),
            proc(12, 11, "sleep", &["sleep", "9"]),
        ]);
        assert_eq!(refusal(&t, &t.0[&10], ME, &[]), Some(DESKTOP));
        assert_eq!(refusal(&t, &t.0[&12], ME, &[]), None);
    }

    #[test]
    fn an_app_left_in_the_shells_unit_can_be_stopped() {
        assert!(!is_session_unit(
            "/a/session.slice/org.gnome.Shell@ubuntu.service"
        ));
        assert!(is_session_unit(
            "/a/session.slice/org.gnome.SettingsDaemon.Power.service"
        ));
    }

    #[test]
    fn a_container_can_be_protected_by_the_name_it_is_listed_under() {
        let t = table([
            proc(1, 0, "systemd", &["init"]),
            proc(10, 1, "conmon", &["conmon", "-c", "abc", "-n", "shop-db"]),
            proc(11, 10, "postgres", &["postgres"]),
        ]);
        let why = |pid, entry: &str| refusal(&t, &t.0[&pid], ME, &[entry.to_string()]);
        let listed = Some("on your protected list");
        assert_eq!(why(10, "postgres (shop-db)"), listed);
        assert_eq!(why(11, "postgres (shop-db)"), listed);
        // Entries that matched before match the same processes, and no more.
        assert_eq!(why(10, "conmon"), listed);
        assert_eq!(why(11, "postgres"), listed);
        assert_eq!(why(10, "postgres"), None);
    }

    #[test]
    fn a_child_of_a_protected_app_is_protected() {
        assert_eq!(why(32, &["My-Editor"]), Some("on your protected list"));
        assert_eq!(why(31, &["helper"]), None);
        assert_eq!(why(52, &["node a.js"]), Some("on your protected list"));
    }
}
