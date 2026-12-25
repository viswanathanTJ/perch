//! `~/.config/perch/config.toml`, and where Perch keeps its files.

use perch_proto::Config;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn xdg_dir(var: &str, fallback: &str) -> Option<PathBuf> {
    let absolute = |v: std::ffi::OsString| Some(PathBuf::from(v)).filter(|p| p.is_absolute());
    let base = std::env::var_os(var).and_then(absolute).or_else(|| {
        std::env::var_os("HOME")
            .and_then(absolute)
            .map(|home| home.join(fallback))
    })?;
    Some(base.join("perch"))
}

pub fn config_dir() -> Option<PathBuf> {
    xdg_dir("XDG_CONFIG_HOME", ".config")
}

pub fn state_dir() -> Option<PathBuf> {
    xdg_dir("XDG_STATE_HOME", ".local/state")
}

/// Deletes Perch's own two folders and nothing else.
pub fn purge() -> io::Result<()> {
    for dir in [config_dir(), state_dir()].into_iter().flatten() {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => println!("removed {}", dir.display()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", dir.display()))),
        }
    }
    Ok(())
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

pub struct Store {
    path: Option<PathBuf>,
    pub config: Config,
    stamp: Stamp,
    /// The file on disk did not parse, so it must not be overwritten.
    unparsable: bool,
}

impl Store {
    pub fn load(path: Option<PathBuf>) -> Store {
        let mut store = Store {
            path,
            config: Config::default(),
            stamp: None,
            unparsable: false,
        };
        store.read();
        store
    }

    /// Picks up edits made by someone else. Returns whether the config changed.
    pub fn reload(&mut self) -> bool {
        if self.path.as_deref().and_then(stamp) == self.stamp {
            return false;
        }
        let before = self.config.clone();
        self.read();
        self.config != before
    }

    fn read(&mut self) {
        let Some(path) = &self.path else { return };
        self.stamp = stamp(path);
        self.unparsable = false;
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.config = Config::default();
                return;
            }
            Err(e) => return eprintln!("perchd: cannot read {}: {e}", path.display()),
        };
        match toml::from_str::<Config>(&text) {
            Ok(config) => self.config = config.sanitized(),
            // The last good config stays, so a typo never drops the protected list.
            Err(e) => {
                self.unparsable = true;
                eprintln!(
                    "perchd: {} is not valid, keeping the previous settings: {e}",
                    path.display()
                );
            }
        }
    }

    pub fn save(&mut self, config: Config) -> Result<(), String> {
        let path = self.path.clone().ok_or("HOME is not set")?;
        let text = toml::to_string_pretty(&config).map_err(|e| e.to_string())?;
        self.write(&path, &text)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        self.config = config;
        self.stamp = stamp(&path);
        Ok(())
    }

    fn write(&mut self, path: &Path, text: &str) -> io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))?;
        if self.unparsable {
            std::fs::rename(path, path.with_extension("toml.broken"))?;
            self.unparsable = false;
        }
        let temp = path.with_extension(format!("toml.{}", std::process::id()));
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::{BarKind, Position, RateUnit, Theme};

    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("perchd-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_saved_config_reads_back() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("sub/config.toml");
        let mut store = Store::load(Some(path.clone()));
        let config = Config {
            refresh_secs: 7,
            protected: vec!["vim".into()],
            ..Config::default()
        };
        store.save(config.clone()).unwrap();
        assert!(!store.reload());
        assert_eq!(Store::load(Some(path)).config, config);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_file_is_kept_and_the_last_good_config_stays() {
        let dir = temp_dir("broken");
        let path = dir.join("config.toml");
        std::fs::write(&path, "protected = [\"vim\"]\nrefresh_secs = 0\n").unwrap();
        let mut store = Store::load(Some(path.clone()));
        assert_eq!(
            (store.config.refresh_secs, store.config.protected.len()),
            (1, 1)
        );

        std::fs::write(&path, "protected = [").unwrap();
        assert!(!store.reload());
        assert_eq!(store.config.protected, ["vim"]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "protected = [");

        store.save(Config::default()).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("config.toml.broken")).unwrap(),
            "protected = ["
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// As 0.1 saved it: before the theme, the bar's position and rows, and the arrows.
    const FROM_0_1: &str = r##"
refresh_secs = 3
start_at_login = false
compact = true
confirm_stop = false
accent = "#2ec27e"
ring = "latency"
protected = ["vim"]

[bar]
hide_labels = true
swap_above = 25.0

[[bar.items]]
kind = "network"
shown = true
style = "label"

[[bar.items]]
kind = "cpu"
shown = false
style = "ring-percent"

[network]
two_lines = false
unit = "short"
decimals = 0

[limits.cpu]
amber = 70.0
red = 90.0

[idle]
min_age_hours = 48
max_cpu = 2.0
ignore = ["postgres"]

[probe]
enabled = false
target = "192.0.2.1:443"
dns_name = "example.org"
interval_secs = 30
"##;

    #[test]
    fn a_0_1_file_keeps_its_choices_and_gets_the_new_defaults() {
        let dir = temp_dir("from-0-1");
        let path = dir.join("config.toml");
        std::fs::write(&path, FROM_0_1).unwrap();
        let config = Store::load(Some(path.clone())).config;

        assert_eq!((config.theme, config.bar.top_apps), (Theme::System, 8));
        // Every item keeps its look: the words were hidden, the arrows shown.
        let network = &config.bar.items[0];
        assert!(network.icon && !network.name && network.position == Position::Right);
        assert!(!config.bar.items[1].name && !config.bar.hide_labels);
        // What was chosen, or saved, in 0.1 stays.
        assert_eq!(config.network.unit, RateUnit::Short);
        assert_eq!(
            (config.refresh_secs, config.compact, config.accent.as_str()),
            (3, true, "#2ec27e")
        );
        assert_eq!(config.protected, ["vim"]);
        let items: Vec<_> = config.bar.items.iter().map(|i| (i.kind, i.shown)).collect();
        assert_eq!(
            items[..2],
            [(BarKind::Network, true), (BarKind::Cpu, false)]
        );
        // The kinds 0.1 did not know of are listed, hidden.
        assert!(items.len() == 8 && items[2..].iter().all(|i| !i.1));
        assert_eq!(config.limits.cpu.amber, 70.0);
        assert_eq!(config.limits.ram, Config::default().limits.ram);
        // Only reading it: the file is not rewritten.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), FROM_0_1);

        // A file that never named the unit now gets KB/s and MB/s.
        std::fs::write(&path, "[network]\ndecimals = 2\n").unwrap();
        assert_eq!(Store::load(Some(path)).config.network.unit, RateUnit::Bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_external_edit_is_picked_up() {
        let dir = temp_dir("edit");
        let path = dir.join("config.toml");
        let mut store = Store::load(Some(path.clone()));
        assert!(!store.reload());
        std::fs::write(&path, "compact = true\n").unwrap();
        assert!(store.reload());
        assert!(store.config.compact);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
