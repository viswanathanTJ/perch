//! XDG autostart entries as `gnome-session` reads them, and switching them without ever
//! writing outside the user's own directory.
use gtk::glib;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const GROUP: &str = "Desktop Entry";
/// Perch's own switch is a setting, not one of these.
const PERCH: &str = "org.perch.Perch.desktop";

/// Where entries are read, in the order that wins, and where the undo notes go.
#[derive(Debug, Clone)]
pub struct Places {
    pub user: PathBuf,
    pub system: Vec<PathBuf>,
    pub undo: PathBuf,
    /// `XDG_CURRENT_DESKTOP`, split.
    pub desktops: Vec<String>,
}

impl Places {
    pub fn of_session() -> Places {
        let data = glib::system_data_dirs()
            .into_iter()
            .map(|d| d.join("gnome/autostart"));
        let config = glib::system_config_dirs()
            .into_iter()
            .map(|d| d.join("autostart"));
        Places {
            user: glib::user_config_dir().join("autostart"),
            system: data.chain(config).collect(),
            undo: state_dir().join("perch/autostart"),
            desktops: std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_else(|_| "GNOME".into())
                .split(':')
                .map(str::to_string)
                .collect(),
        }
    }
}

/// GLib 2.72 has a call for this, newer than what Perch is built against.
fn state_dir() -> PathBuf {
    let set = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    set.filter(|p| p.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".local/state"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The file name, which is what one entry overrides another by.
    pub file: String,
    pub name: String,
    pub about: String,
    pub icon: Option<String>,
    /// What it runs, to find it among the running apps.
    pub program: String,
    /// The `/opt` directory it is run from, whose other programs are the same product.
    pub home: Option<String>,
    pub on: bool,
    /// A system directory has it too.
    pub system: bool,
}

/// A file `gnome-session` would load.
struct Desktop {
    keys: glib::KeyFile,
    argv: Vec<String>,
}

impl Desktop {
    fn load(path: &Path) -> Option<Desktop> {
        let keys = glib::KeyFile::new();
        keys.load_from_file(path, glib::KeyFileFlags::NONE).ok()?;
        if keys.string(GROUP, "Type").ok()? != "Application" {
            return None;
        }
        // A missing program means the entry is skipped, and the next directory's wins.
        let found = |program: &str| glib::find_program_in_path(program).is_some();
        if let Ok(program) = keys.string(GROUP, "TryExec") {
            if !found(&program) {
                return None;
            }
        }
        let argv: Vec<String> = match keys.string(GROUP, "Exec") {
            Ok(exec) => glib::shell_parse_argv(exec.as_str())
                .ok()?
                .into_iter()
                .filter_map(|a| a.into_string().ok())
                .collect(),
            Err(_) => Vec::new(),
        };
        if argv.first().is_some_and(|p| !found(p)) {
            return None;
        }
        Some(Desktop { keys, argv })
    }

    fn flag(&self, key: &str) -> Option<bool> {
        self.keys.boolean(GROUP, key).ok()
    }

    fn list(&self, key: &str) -> Vec<String> {
        let value = self.keys.string(GROUP, key);
        let value = value.as_ref().map(|v| v.as_str()).unwrap_or_default();
        value
            .split(';')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn text(&self, key: &str) -> Option<String> {
        let value = self.keys.locale_string(GROUP, key, None).ok()?;
        Some(value.to_string()).filter(|v| !v.is_empty())
    }

    /// Whether this desktop's session would ever consider it.
    fn applies(&self, desktops: &[String]) -> bool {
        let phase = self.keys.string(GROUP, "X-GNOME-Autostart-Phase");
        shows_in(&self.list("OnlyShowIn"), &self.list("NotShowIn"), desktops)
            && phase.map_or(true, |p| p == "Application")
            && self.flag("X-GNOME-HiddenUnderSystemd") != Some(true)
            && self.flag("X-systemd-skip") != Some(true)
    }

    fn on(&self) -> bool {
        self.flag("Hidden") != Some(true) && self.flag("X-GNOME-Autostart-enabled") != Some(false)
    }
}

/// The desktop specification's rule: the first of the session's desktops to be named in
/// either list decides.
fn shows_in(only: &[String], not: &[String], desktops: &[String]) -> bool {
    for desktop in desktops {
        if only.contains(desktop) {
            return true;
        }
        if not.contains(desktop) {
            return false;
        }
    }
    only.is_empty()
}

fn names(places: &Places) -> BTreeSet<String> {
    std::iter::once(&places.user)
        .chain(&places.system)
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".desktop") && n != PERCH)
        .collect()
}

/// The first system file of this name that loads.
fn system_file(places: &Places, file: &str) -> Option<(PathBuf, Desktop)> {
    places.system.iter().find_map(|dir| {
        let path = dir.join(file);
        Desktop::load(&path).map(|d| (path, d))
    })
}

/// The system's words for what an entry is, or its program.
fn program(argv: &[String]) -> String {
    let base = |a: &str| a.rsplit('/').next().unwrap_or(a).to_string();
    let mut rest = argv
        .iter()
        .skip_while(|a| a.ends_with("/env") || *a == "env" || a.contains('='));
    let Some(first) = rest.next() else {
        return String::new();
    };
    let first = base(first);
    // `flatpak run org.example.App` and `snap run name` are about the thing run.
    if first == "flatpak" || first == "snap" {
        let named = rest.find(|a| !a.starts_with('-') && *a != "run");
        return named.map_or(first, |a| base(a));
    }
    first
}

fn vendor_dir(path: &str) -> Option<String> {
    let (vendor, _) = path.strip_prefix("/opt/")?.split_once('/')?;
    Some(format!("/opt/{vendor}/"))
}

/// Programs whose name tells nothing about what an entry does.
pub fn says_nothing(program: &str) -> bool {
    [
        "sh", "bash", "python", "python3", "perl", "node", "java", "true",
    ]
    .contains(&program)
}

/// Every entry this desktop knows about, by name.
pub fn list(places: &Places) -> Vec<Entry> {
    let mut entries: Vec<Entry> = names(places)
        .into_iter()
        .filter_map(|file| {
            let mine = Desktop::load(&places.user.join(&file));
            let system = system_file(places, &file);
            let has_system = system.is_some();
            let from_user = mine.is_some();
            let entry = mine.or(system.map(|(_, d)| d))?;
            // Hidden by a system directory means there is no such entry at all.
            let gone = !from_user && entry.flag("Hidden") == Some(true);
            if gone || !entry.applies(&places.desktops) {
                return None;
            }
            let program = program(&entry.argv);
            Some(Entry {
                name: entry
                    .text("Name")
                    .unwrap_or_else(|| file.trim_end_matches(".desktop").to_string()),
                about: entry
                    .text("Comment")
                    .or_else(|| entry.text("GenericName"))
                    // Else its program, unless that only runs or does nothing.
                    .or_else(|| Some(program.clone()).filter(|p| !says_nothing(p)))
                    .unwrap_or_default(),
                icon: entry.text("Icon"),
                on: entry.on(),
                system: has_system,
                home: entry.argv.iter().find_map(|a| vendor_dir(a)),
                program,
                file,
            })
        })
        .collect();
    entries.sort_by_cached_key(|e| e.name.to_lowercase());
    entries
}

/// Replaces, adds or (with `None`) removes a key of the main group, leaving every other
/// line exactly as it was.
fn set_key(text: &str, key: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let header = format!("[{GROUP}]");
    let Some(start) = lines.iter().position(|l| l.trim() == header) else {
        return text.to_string();
    };
    let end = lines[start + 1..]
        .iter()
        .position(|l| l.starts_with('['))
        .map_or(lines.len(), |i| start + 1 + i);
    let is_key = |l: &String| l.split_once('=').is_some_and(|(k, _)| k.trim() == key);
    if let Some(at) = (start + 1..end).find(|&i| is_key(&lines[i])) {
        match value {
            Some(value) => {
                let newline = if lines[at].ends_with('\n') { "\n" } else { "" };
                lines[at] = format!("{key}={value}{newline}");
            }
            None => drop(lines.remove(at)),
        }
    } else if let Some(value) = value {
        // After the group's last setting, ahead of the blank lines and comments before
        // the next group.
        let last = (start..end)
            .rev()
            .find(|&i| {
                let l = lines[i].trim();
                !l.is_empty() && !l.starts_with('#')
            })
            .unwrap_or(start);
        if !lines[last].ends_with('\n') {
            lines[last].push('\n');
        }
        lines.insert(last + 1, format!("{key}={value}\n"));
    }
    lines.concat()
}

fn key_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let header = format!("[{GROUP}]");
    text.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim())
}

fn text_is_on(text: &str) -> bool {
    key_value(text, "Hidden") != Some("true")
        && key_value(text, "X-GNOME-Autostart-enabled") != Some("false")
}

fn switched(text: &str, on: bool) -> String {
    if !on {
        return set_key(text, "Hidden", Some("true"));
    }
    let mut text = text.to_string();
    if key_value(&text, "Hidden") == Some("true") {
        text = set_key(&text, "Hidden", None);
    }
    if key_value(&text, "X-GNOME-Autostart-enabled") == Some("false") {
        text = set_key(&text, "X-GNOME-Autostart-enabled", Some("true"));
    }
    text
}

fn without_switches(text: &str) -> String {
    let text = set_key(text, "Hidden", None);
    set_key(&text, "X-GNOME-Autostart-enabled", None)
}

/// What the user's file was.
#[derive(Debug, Clone, PartialEq)]
enum Before {
    Absent,
    File(String),
    /// A symbolic link, often to the application's own desktop file.
    Link(PathBuf),
}

fn snapshot(path: &Path) -> io::Result<Before> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Before::Absent),
        Err(e) => Err(e),
        Ok(found) if found.file_type().is_symlink() => Ok(Before::Link(fs::read_link(path)?)),
        Ok(_) => Ok(Before::File(fs::read_to_string(path)?)),
    }
}

/// Replaces whatever is at `path` in one step, never writing through a link.
fn put(path: &Path, what: &Before) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let temporary = dir.join(format!(".{}.perch", name.to_string_lossy()));
    match fs::remove_file(&temporary) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match what {
        Before::Absent => {
            return match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
        Before::File(text) => fs::write(&temporary, text)?,
        Before::Link(target) => std::os::unix::fs::symlink(target, &temporary)?,
    }
    fs::rename(&temporary, path)
}

fn note_path(places: &Places, file: &str) -> PathBuf {
    places.undo.join(format!("{file}.json"))
}

/// The state before the last switch, if the file is still what that switch wrote.
fn undo_note(places: &Places, file: &str, now: &Before) -> Option<Before> {
    let text = fs::read_to_string(note_path(places, file)).ok()?;
    let note: Value = serde_json::from_str(&text).ok()?;
    if *now != Before::File(note["after"].as_str()?.to_string()) {
        return None;
    }
    let before = &note["before"];
    Some(match (before["file"].as_str(), before["link"].as_str()) {
        (Some(text), _) => Before::File(text.to_string()),
        (_, Some(target)) => Before::Link(target.into()),
        _ => Before::Absent,
    })
}

fn keep_note(places: &Places, file: &str, before: &Before, after: &str) -> io::Result<()> {
    let before = match before {
        Before::Absent => Value::Null,
        Before::File(text) => json!({ "file": text }),
        Before::Link(target) => json!({ "link": target.to_string_lossy() }),
    };
    fs::create_dir_all(&places.undo)?;
    let note = json!({ "before": before, "after": after });
    fs::write(note_path(places, file), note.to_string())
}

/// Starts or stops an entry starting at login. Switching back gives the very file, link or
/// absence there was before.
pub fn set(places: &Places, file: &str, on: bool) -> io::Result<()> {
    let path = places.user.join(file);
    let now = snapshot(&path)?;
    let system = system_file(places, file)
        .map(|(path, _)| fs::read_to_string(path))
        .transpose()?;

    if let Some(before) = undo_note(places, file, &now) {
        let was_on = match &before {
            Before::Absent => system.as_deref().map(text_is_on),
            Before::File(text) => Some(text_is_on(text)),
            // A link points at a file that says what it says.
            Before::Link(target) => fs::read_to_string(places.user.join(target))
                .ok()
                .map(|t| text_is_on(&t)),
        };
        if was_on == Some(on) {
            put(&path, &before)?;
            return fs::remove_file(note_path(places, file));
        }
    }

    let text = if Desktop::load(&path).is_some() {
        fs::read_to_string(&path)?
    } else {
        system.clone().ok_or(io::ErrorKind::NotFound)?
    };
    let text = switched(&text, on);
    // A copy that says nothing the system's file does not is better gone.
    let redundant = system.as_deref().is_some_and(|system| {
        text_is_on(system) == on && without_switches(system) == without_switches(&text)
    });
    if redundant {
        return put(&path, &Before::Absent);
    }
    keep_note(places, file, &now, &text)?;
    put(&path, &Before::File(text))
}

/// Keeps why the daemon protected an entry's program when it was switched off, which
/// cannot be asked once it no longer runs. `None` forgets it.
pub fn remember(places: &Places, file: &str, reason: Option<&str>) -> io::Result<()> {
    let path = places.undo.join(format!("{file}.why"));
    match reason {
        Some(reason) => {
            fs::create_dir_all(&places.undo)?;
            fs::write(path, reason)
        }
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

pub fn remembered(places: &Places, file: &str) -> Option<String> {
    fs::read_to_string(places.undo.join(format!("{file}.why"))).ok()
}

/// Makes an installed application start at login.
pub fn add(places: &Places, source: &Path) -> io::Result<()> {
    let file = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let path = places.user.join(file);
    if Desktop::load(&path).is_some() || system_file(places, file).is_some() {
        return set(places, file, true);
    }
    let text = switched(&fs::read_to_string(source)?, true);
    put(&path, &Before::File(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A private set of directories, removed when the test ends.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let root =
                std::env::temp_dir().join(format!("perch-autostart-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for dir in ["user", "system", "vendor"] {
                fs::create_dir_all(root.join(dir)).unwrap();
            }
            Temp(root)
        }

        fn places(&self) -> Places {
            Places {
                user: self.0.join("user"),
                system: vec![self.0.join("vendor"), self.0.join("system")],
                undo: self.0.join("state"),
                desktops: vec!["ubuntu".into(), "GNOME".into()],
            }
        }

        fn write(&self, file: &str, text: &str) {
            fs::write(self.0.join(file), text).unwrap();
        }

        fn read(&self, file: &str) -> Option<String> {
            fs::read_to_string(self.0.join(file)).ok()
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn desktop(name: &str, extra: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true --quiet\n{extra}")
    }

    fn state(places: &Places) -> Vec<(String, bool)> {
        list(places).into_iter().map(|e| (e.name, e.on)).collect()
    }

    #[test]
    fn lists_what_the_session_would_consider() {
        let t = Temp::new("list");
        t.write("system/a.desktop", &desktop("A", ""));
        t.write("system/b.desktop", &desktop("B", ""));
        t.write("user/b.desktop", &desktop("B mine", "Hidden=true\n"));
        t.write("system/kde.desktop", &desktop("K", "OnlyShowIn=KDE;\n"));
        t.write("system/not.desktop", &desktop("N", "NotShowIn=GNOME;\n"));
        t.write(
            "system/first.desktop",
            &desktop("F", "NotShowIn=GNOME;\nOnlyShowIn=ubuntu;\n"),
        );
        t.write(
            "system/try.desktop",
            &desktop("T", "TryExec=perch-no-such-program\n"),
        );
        t.write(
            "system/early.desktop",
            &desktop("E", "X-GNOME-Autostart-Phase=Initialization\n"),
        );
        t.write(
            "system/unit.desktop",
            &desktop("U", "X-GNOME-HiddenUnderSystemd=true\n"),
        );
        t.write("system/masked.desktop", &desktop("M", "Hidden=true\n"));
        t.write(
            "system/off.desktop",
            &desktop("O", "X-GNOME-Autostart-enabled=false\n"),
        );
        t.write("system/c.desktop", &desktop("C", ""));
        t.write("vendor/c.desktop", &desktop("C vendor", ""));
        // Not loadable, so the system's one is what starts.
        t.write("system/stub.desktop", &desktop("S", ""));
        t.write("user/stub.desktop", "[Desktop Entry]\nHidden=true\n");
        t.write("system/org.perch.Perch.desktop", &desktop("Perch", ""));
        t.write("system/note.txt", "no");
        let names = |v: &[(&str, bool)]| -> Vec<(String, bool)> {
            v.iter().map(|&(n, on)| (n.to_string(), on)).collect()
        };
        assert_eq!(
            state(&t.places()),
            names(&[
                ("A", true),
                ("B mine", false),
                ("C vendor", true),
                ("F", true),
                ("O", false),
                ("S", true),
            ])
        );
    }

    #[test]
    fn a_system_entry_is_overridden_and_then_left_alone_again() {
        let t = Temp::new("system");
        let original = desktop("A", "X-Unknown=kept\n# a note\n");
        t.write("system/a.desktop", &original);
        let places = t.places();
        set(&places, "a.desktop", false).unwrap();
        // Everything is carried over, with the switch after the last setting.
        let expected = original.replace("kept\n", "kept\nHidden=true\n");
        assert_eq!(t.read("user/a.desktop").unwrap(), expected);
        assert_eq!(state(&places), [("A".to_string(), false)]);
        assert_eq!(t.read("system/a.desktop").unwrap(), original);
        set(&places, "a.desktop", true).unwrap();
        assert_eq!(t.read("user/a.desktop"), None);
        assert_eq!(state(&places), [("A".to_string(), true)]);
    }

    #[test]
    fn a_system_entry_that_ships_off_can_be_turned_on_and_back() {
        let t = Temp::new("ships-off");
        t.write(
            "system/a.desktop",
            &desktop("A", "X-GNOME-Autostart-enabled=false\n"),
        );
        let places = t.places();
        set(&places, "a.desktop", true).unwrap();
        assert_eq!(state(&places), [("A".to_string(), true)]);
        set(&places, "a.desktop", false).unwrap();
        assert_eq!(t.read("user/a.desktop"), None);
    }

    #[test]
    fn a_users_file_comes_back_byte_for_byte() {
        for (name, extra) in [
            (
                "plain",
                "# mine\nX-Extra = spaced \n\n[Desktop Action new]\nName=New\n",
            ),
            ("false", "Hidden=false\n"),
            ("gnome-off", "X-GNOME-Autostart-enabled=false\nZ=1"),
        ] {
            let t = Temp::new(name);
            let original = desktop("A", extra);
            t.write("user/a.desktop", &original);
            let places = t.places();
            let was = state(&places)[0].1;
            set(&places, "a.desktop", !was).unwrap();
            assert_eq!(state(&places)[0].1, !was, "{name}");
            set(&places, "a.desktop", was).unwrap();
            assert_eq!(t.read("user/a.desktop").unwrap(), original, "{name}");
        }
    }

    #[test]
    fn a_new_key_stays_in_the_main_group() {
        let text = "[Desktop Entry]\nName=A\n\n# next\n[Desktop Action x]\nHidden=no\n";
        assert_eq!(
            set_key(text, "Hidden", Some("true")),
            "[Desktop Entry]\nName=A\nHidden=true\n\n# next\n[Desktop Action x]\nHidden=no\n"
        );
        assert_eq!(
            set_key("[Desktop Entry]\nName=A", "Hidden", Some("true")),
            "[Desktop Entry]\nName=A\nHidden=true\n"
        );
    }

    #[test]
    fn an_edit_made_since_is_kept() {
        let t = Temp::new("edited");
        t.write("system/a.desktop", &desktop("A", ""));
        let places = t.places();
        set(&places, "a.desktop", false).unwrap();
        let edited = t
            .read("user/a.desktop")
            .unwrap()
            .replace("--quiet", "--loud");
        t.write("user/a.desktop", &edited);
        set(&places, "a.desktop", true).unwrap();
        assert!(t.read("user/a.desktop").unwrap().contains("--loud"));
        assert_eq!(state(&places), [("A".to_string(), true)]);
    }

    #[test]
    fn a_link_stays_a_link_and_its_target_is_never_written() {
        let t = Temp::new("link");
        let original = desktop("A", "");
        t.write("vendor-app.desktop", &original);
        let target = t.0.join("vendor-app.desktop");
        std::os::unix::fs::symlink(&target, t.0.join("user/a.desktop")).unwrap();
        let places = t.places();
        set(&places, "a.desktop", false).unwrap();
        assert_eq!(t.read("vendor-app.desktop").unwrap(), original);
        assert_eq!(state(&places), [("A".to_string(), false)]);
        set(&places, "a.desktop", true).unwrap();
        assert_eq!(fs::read_link(t.0.join("user/a.desktop")).unwrap(), target);
    }

    #[test]
    fn without_the_note_a_plain_override_is_still_removed() {
        let t = Temp::new("no-note");
        t.write("system/a.desktop", &desktop("A", "X=1\n"));
        let places = t.places();
        set(&places, "a.desktop", false).unwrap();
        fs::remove_dir_all(&places.undo).unwrap();
        set(&places, "a.desktop", true).unwrap();
        assert_eq!(t.read("user/a.desktop"), None);
    }

    #[test]
    fn adding_an_app_copies_it_or_turns_the_entry_on() {
        let t = Temp::new("add");
        t.write("vendor-app.desktop", &desktop("New", "Hidden=true\n"));
        t.write("system/a.desktop", &desktop("A", ""));
        t.write("a.desktop", &desktop("A from the menu", ""));
        let places = t.places();
        add(&places, &t.0.join("vendor-app.desktop")).unwrap();
        set(&places, "a.desktop", false).unwrap();
        add(&places, &t.0.join("a.desktop")).unwrap();
        assert_eq!(t.read("user/a.desktop"), None);
        assert_eq!(
            state(&places),
            [("A".to_string(), true), ("New".to_string(), true)]
        );
    }

    #[test]
    fn a_reason_is_kept_until_forgotten() {
        let temp = Temp::new("why");
        let places = temp.places();
        assert_eq!(remembered(&places, "a.desktop"), None);
        remember(&places, "a.desktop", Some("VPN client")).unwrap();
        assert_eq!(
            remembered(&places, "a.desktop").as_deref(),
            Some("VPN client")
        );
        remember(&places, "a.desktop", None).unwrap();
        remember(&places, "a.desktop", None).unwrap();
        assert_eq!(remembered(&places, "a.desktop"), None);
    }

    #[test]
    fn a_vendors_directory_is_read_off_the_command() {
        assert_eq!(
            vendor_dir("/opt/vendor/scripts/tray.sh").as_deref(),
            Some("/opt/vendor/")
        );
        assert_eq!(vendor_dir("/usr/bin/tray"), None);
        assert_eq!(vendor_dir("/opt/tray"), None);
    }

    #[test]
    fn programs_are_seen_past_wrappers() {
        let argv = |s: &str| program(&s.split(' ').map(str::to_string).collect::<Vec<_>>());
        assert_eq!(argv("env A=b /snap/bin/slack %U"), "slack");
        assert_eq!(
            argv("/usr/bin/flatpak run --branch=stable org.gimp.GIMP"),
            "org.gimp.GIMP"
        );
        assert_eq!(argv("snap run spotify"), "spotify");
        assert_eq!(argv("/usr/bin/nextcloud --background"), "nextcloud");
    }
}
