//! Whether GNOME shows Perch in the top bar, and turning that on.
use gtk::glib::variant::ToVariant;
use gtk::prelude::*;
use gtk::{gio, glib};

const UUID: &str = "perch@perch.org";
const SHELL: &str = "org.gnome.Shell";
/// The settings schema, spelled unlike the bus name.
const SCHEMA: &str = "org.gnome.shell";
const EXTENSIONS: &str = "org.gnome.Shell.Extensions";
const ENABLED: &str = "enabled-extensions";
const DISABLED: &str = "disabled-extensions";
const ALL_OFF: &str = "disable-user-extensions";
const VERSION: &str = "version-name";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBar {
    Shown,
    /// It shows, but GNOME still runs the code from before an upgrade.
    Outdated,
    /// GNOME runs no extension at all until this is switched back on.
    ExtensionsOff,
    /// GNOME knows the extension, and it is off.
    Off,
    /// Installed after login: GNOME looks for new extensions only when a session starts.
    NeedsLogin {
        /// It will be on after that login.
        enabled: bool,
    },
    /// The extension failed, or does not support this GNOME version.
    Broken,
    /// Not GNOME, or the extension is not installed.
    Unavailable,
}

/// What to say, and the button that goes with it.
#[derive(Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: &'static str,
    pub button: Option<&'static str>,
}

impl TopBar {
    pub fn notice(self) -> Option<Notice> {
        let (text, button) = match self {
            TopBar::Shown | TopBar::Unavailable => return None,
            TopBar::Outdated => (
                "Log out and back in to finish updating Perch in the top bar",
                Some("Log Out…"),
            ),
            TopBar::ExtensionsOff => (
                "Extensions are switched off in GNOME. Switching them on affects all your \
                 extensions, not only Perch",
                Some("Switch On Extensions"),
            ),
            TopBar::Off => ("Perch is not in the top bar", Some("Turn On")),
            TopBar::NeedsLogin { enabled: false } => (
                "Perch is not in the top bar. It needs one log out after you turn it on",
                Some("Turn On"),
            ),
            TopBar::NeedsLogin { enabled: true } => (
                "Log out and back in to see Perch in the top bar",
                Some("Log Out…"),
            ),
            TopBar::Broken => ("GNOME could not load Perch’s top bar extension", None),
        };
        Some(Notice { text, button })
    }
}

struct Facts {
    /// GNOME's number for a loaded extension, `None` when it does not know it.
    state: Option<f64>,
    installed: bool,
    enabled: bool,
    all_off: bool,
    /// The files on disk are another version than the one GNOME loaded.
    outdated: bool,
}

fn judge(facts: Facts) -> TopBar {
    match facts.state.map(|s| s as i64) {
        // ACTIVE, ACTIVATING
        Some(1 | 8) if facts.outdated => TopBar::Outdated,
        Some(1 | 8) => TopBar::Shown,
        None if !facts.installed => TopBar::Unavailable,
        _ if facts.all_off => TopBar::ExtensionsOff,
        // ERROR, OUT_OF_DATE
        Some(3 | 4) => TopBar::Broken,
        Some(_) => TopBar::Off,
        None => TopBar::NeedsLogin {
            enabled: facts.enabled,
        },
    }
}

/// With "Start at login" on, whether Perch turns its own icon on. `asked` is the user
/// having just switched that on; `chosen`, them having ever switched the icon on or off.
fn turns_itself_on(state: TopBar, asked: bool, chosen: bool) -> bool {
    let off = matches!(state, TopBar::Off | TopBar::NeedsLogin { enabled: false });
    off && (asked || !chosen)
}

/// Whether `metadata.json`, as it is on disk now, names another version than GNOME loaded.
/// GNOME reads it once per login. A version missing on one side only is older.
/// Raise that version only when the extension changes: a new one asks for a log out.
fn outdated(on_disk: &str, loaded: Option<&str>) -> bool {
    serde_json::from_str::<serde_json::Value>(on_disk)
        .is_ok_and(|metadata| metadata[VERSION].as_str() != loaded)
}

fn metadata() -> String {
    format!("gnome-shell/extensions/{UUID}/metadata.json")
}

fn installed() -> bool {
    std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .any(|dir| dir.join(metadata()).exists())
}

fn shell_settings() -> Option<gio::Settings> {
    // Creating settings for a schema that is not installed aborts the program.
    gio::SettingsSchemaSource::default()?.lookup(SCHEMA, true)?;
    Some(gio::Settings::new(SCHEMA))
}

fn lists(settings: &gio::Settings, key: &str) -> bool {
    settings.strv(key).iter().any(|id| id == UUID)
}

async fn ask(
    name: &str,
    path: &str,
    interface: &str,
    method: &str,
    arguments: glib::Variant,
) -> Result<glib::Variant, glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::Session).await?;
    bus.call_future(
        Some(name),
        path,
        interface,
        method,
        Some(&arguments),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        5_000,
    )
    .await
}

pub async fn look() -> TopBar {
    let info = ask(
        SHELL,
        "/org/gnome/Shell",
        EXTENSIONS,
        "GetExtensionInfo",
        (UUID,).to_variant(),
    )
    .await;
    let Ok(info) = info else {
        return TopBar::Unavailable;
    };
    let info = glib::VariantDict::new(Some(&info.child_value(0)));
    let text = |key| info.lookup::<String>(key).ok().flatten();
    // The directory GNOME loaded from, which a copy in the home folder can change.
    let on_disk =
        text("path").and_then(|path| std::fs::read_to_string(format!("{path}/metadata.json")).ok());
    let settings = shell_settings();
    let settings = settings.as_ref();
    judge(Facts {
        state: info.lookup::<f64>("state").ok().flatten(),
        installed: installed(),
        enabled: settings.is_some_and(|s| lists(s, ENABLED) && !lists(s, DISABLED)),
        all_off: settings.is_some_and(|s| s.boolean(ALL_OFF)),
        outdated: on_disk.is_some_and(|file| outdated(&file, text(VERSION).as_deref())),
    })
}

/// Turns the extension on, now or for the next login. This is what
/// `gnome-extensions enable` does, which refuses one that GNOME has not seen yet.
/// `all` also flips GNOME's switch for every extension.
///
/// GNOME Shell starts an extension twice, and fails it, when two writes that each leave it
/// newly enabled reach it together. So only the last write here may enable it.
pub async fn turn_on(all: bool) -> Result<(), glib::BoolError> {
    let settings = shell_settings().ok_or_else(|| glib::bool_error!("GNOME Shell is missing"))?;
    let others = |key| -> Vec<glib::GString> {
        let ids = settings.strv(key);
        ids.iter()
            .filter(|id| *id != UUID)
            .map(|id| id.to_owned().into())
            .collect()
    };
    let settle = || async {
        gio::Settings::sync();
        glib::timeout_future(std::time::Duration::from_millis(500)).await;
    };
    let mut written = false;
    if !lists(&settings, ENABLED) {
        let mut enabled = others(ENABLED);
        enabled.push(UUID.into());
        settings.set_strv(ENABLED, enabled)?;
        written = true;
    }
    if lists(&settings, DISABLED) {
        if written {
            settle().await;
        }
        settings.set_strv(DISABLED, others(DISABLED))?;
        written = true;
    }
    if all && settings.boolean(ALL_OFF) {
        if written {
            settle().await;
        }
        settings.set_boolean(ALL_OFF, false)?;
    }
    gio::Settings::sync();
    Ok(())
}

/// Puts what the next login needs in place. Returns whether it changed anything.
pub async fn keep_autostart(asked: bool) -> Result<bool, glib::BoolError> {
    let state = look().await;
    let chosen = shell_settings().is_some_and(|s| lists(&s, ENABLED) || lists(&s, DISABLED));
    if !turns_itself_on(state, asked, chosen) {
        return Ok(false);
    }
    turn_on(false).await.map(|()| true)
}

/// Opens GNOME's own log out dialog, which asks first.
pub async fn log_out() -> Result<(), glib::Error> {
    ask(
        "org.gnome.SessionManager",
        "/org/gnome/SessionManager",
        "org.gnome.SessionManager",
        "Logout",
        (0u32,).to_variant(),
    )
    .await
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(state: Option<f64>) -> Facts {
        Facts {
            state,
            installed: true,
            enabled: false,
            all_off: false,
            outdated: false,
        }
    }

    #[test]
    fn an_extension_gnome_has_not_seen_needs_a_login() {
        let new = judge(facts(None));
        assert_eq!(new, TopBar::NeedsLogin { enabled: false });
        assert_eq!(new.notice().unwrap().button, Some("Turn On"));
        let waiting = judge(Facts {
            enabled: true,
            ..facts(None)
        });
        assert_eq!(waiting.notice().unwrap().button, Some("Log Out…"));
    }

    #[test]
    fn nothing_is_said_when_it_shows_or_cannot() {
        assert_eq!(judge(facts(Some(1.0))).notice(), None);
        let absent = Facts {
            installed: false,
            all_off: true,
            ..facts(None)
        };
        assert_eq!(judge(absent).notice(), None);
    }

    #[test]
    fn off_and_broken_differ() {
        assert_eq!(judge(facts(Some(2.0))), TopBar::Off);
        assert_eq!(judge(facts(Some(6.0))), TopBar::Off);
        assert_eq!(judge(facts(Some(4.0))), TopBar::Broken);
    }

    #[test]
    fn old_code_still_running_asks_for_a_log_out() {
        let old = judge(Facts {
            outdated: true,
            ..facts(Some(1.0))
        });
        assert_eq!(old, TopBar::Outdated);
        assert_eq!(old.notice().unwrap().button, Some("Log Out…"));
    }

    #[test]
    fn versions_are_compared_and_a_missing_one_is_older() {
        let new = r#"{"uuid": "perch@perch.org", "version-name": "0.2.0"}"#;
        let old = r#"{"uuid": "perch@perch.org"}"#;
        assert!(outdated(new, None));
        assert!(outdated(new, Some("0.1.0")));
        assert!(outdated(old, Some("0.2.0")));
        assert!(!outdated(new, Some("0.2.0")));
        assert!(!outdated(old, None));
        assert!(!outdated("half-written", Some("0.2.0")));
    }

    #[test]
    fn switched_off_extensions_are_said_before_anything_about_perch() {
        for state in [None, Some(2.0), Some(6.0)] {
            let off = judge(Facts {
                all_off: true,
                enabled: true,
                ..facts(state)
            });
            assert_eq!(off, TopBar::ExtensionsOff);
            assert!(off.notice().unwrap().text.contains("all your extensions"));
        }
    }

    #[test]
    fn start_at_login_turns_the_icon_on_but_never_against_the_user() {
        let fresh = TopBar::NeedsLogin { enabled: false };
        for state in [TopBar::Off, fresh] {
            assert!(turns_itself_on(state, false, false));
            assert!(!turns_itself_on(state, false, true));
            assert!(turns_itself_on(state, true, true));
        }
        assert!(!turns_itself_on(TopBar::ExtensionsOff, true, false));
        assert!(!turns_itself_on(TopBar::Shown, true, false));
    }
}
