//! The installed applications: where each came from, how much room it takes, when it was
//! last used, and which store can take it off. Nothing here changes the system.
use gtk::gio::prelude::*;
use gtk::{gio, glib};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SNAP_APPS: &str = "/var/lib/snapd/desktop/applications";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Deb,
    Rpm,
    Snap,
    Flatpak,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Deb => "Deb",
            Source::Rpm => "RPM",
            Source::Snap => "Snap",
            Source::Flatpak => "Flatpak",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct App {
    /// The desktop file's name, such as `org.gnome.Nautilus.desktop`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub description: String,
    pub icon: Option<gio::Icon>,
    pub source: Option<Source>,
    /// The package, snap or Flatpak it belongs to. Several apps can share one.
    pub package: Option<String>,
    pub size: Option<u64>,
    /// Unix seconds, when GNOME has noted it.
    pub last_opened: Option<u64>,
}

/// What can be moved to another thread.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub id: String,
    pub path: PathBuf,
    pub snap: Option<String>,
    pub flatpak: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Measured {
    pub source: Option<Source>,
    pub package: Option<String>,
    pub size: Option<u64>,
}

/// Where the desktop file of this name lives, by the precedence of the data directories.
fn desktop_file(id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .map(|d| d.join("applications").join(id))
        .find(|p| p.is_file())
}

/// The applications a menu would show, without what takes long to work out.
pub fn scan() -> (Vec<App>, Vec<Found>) {
    let mut dirs = vec![glib::user_data_dir()];
    dirs.extend(glib::system_data_dirs());
    let mut apps = Vec::new();
    let mut found = Vec::new();
    for info in gio::AppInfo::all() {
        let Some(id) = info.id().filter(|_| info.should_show()) else {
            continue;
        };
        let Some(path) = desktop_file(&id, &dirs) else {
            continue;
        };
        let keys = glib::KeyFile::new();
        let read = keys.load_from_file(&path, glib::KeyFileFlags::NONE).is_ok();
        let text = |key: &str| {
            let value = keys.string("Desktop Entry", key).ok().filter(|_| read);
            value.map(|v| v.to_string())
        };
        found.push(Found {
            id: id.to_string(),
            path: path.clone(),
            snap: text("X-SnapInstanceName"),
            flatpak: text("X-Flatpak"),
        });
        apps.push(App {
            id: id.to_string(),
            path,
            name: info.display_name().to_string(),
            description: info.description().map(Into::into).unwrap_or_default(),
            icon: info.icon(),
            ..App::default()
        });
    }
    (apps, found)
}

/// Sources and sizes. Reads package databases and may run `rpm`, so off the main thread.
pub fn measure(found: &[Found]) -> HashMap<String, Measured> {
    let mut measured = HashMap::new();
    let mut unpackaged = Vec::new();
    for app in found {
        let own = if app.snap.is_some() || app.path.starts_with(SNAP_APPS) {
            Some(snap(app, Path::new("/")))
        } else {
            flatpak(app)
        };
        match own {
            Some(own) => drop(measured.insert(app.id.clone(), own)),
            None => unpackaged.push(app),
        }
    }
    let files: Vec<(String, PathBuf)> = unpackaged
        .iter()
        .map(|a| {
            // A link to a packaged file belongs to that package.
            let real = fs::canonicalize(&a.path).unwrap_or_else(|_| a.path.clone());
            (a.id.clone(), real)
        })
        .collect();
    let wanted: HashSet<&str> = files.iter().filter_map(|(_, p)| p.to_str()).collect();
    let dpkg = Path::new("/var/lib/dpkg");
    let (source, owners) = if dpkg.join("status").is_file() {
        (Source::Deb, deb_owners(dpkg, &wanted))
    } else {
        (Source::Rpm, rpm_owners(&wanted))
    };
    for (id, path) in files {
        let owner = path.to_str().and_then(|p| owners.get(p));
        let own = owner.map_or_else(Measured::default, |(package, size)| Measured {
            source: Some(source),
            package: Some(package.clone()),
            size: *size,
        });
        measured.insert(id, own);
    }
    measured
}

/// The mounted revision's file is what the snap takes up.
fn snap(app: &Found, root: &Path) -> Measured {
    let file = app.path.file_name().and_then(|n| n.to_str());
    let name = app
        .snap
        .clone()
        .or_else(|| file.and_then(|f| f.split_once('_')).map(|(n, _)| n.into()));
    let size = name.as_ref().and_then(|name| {
        let revision = fs::read_link(root.join("snap").join(name).join("current")).ok()?;
        let image = format!("{name}_{}.snap", revision.to_str()?);
        let image = root.join("var/lib/snapd/snaps").join(image);
        Some(fs::metadata(image).ok()?.len())
    });
    Measured {
        source: Some(Source::Snap),
        package: name,
        size,
    }
}

/// Flatpak exports desktop files under `flatpak/exports`, beside `flatpak/app`.
fn flatpak(app: &Found) -> Option<Measured> {
    let base = app
        .path
        .ancestors()
        .find(|p| p.ends_with("flatpak/exports"))
        .and_then(Path::parent);
    if base.is_none() && app.flatpak.is_none() {
        return None;
    }
    let name = app
        .flatpak
        .clone()
        .unwrap_or_else(|| app.id.trim_end_matches(".desktop").to_string());
    let size = base.and_then(|base| {
        let deployed = base.join("app").join(&name).join("current/active");
        // The two links resolve to the checked-out files.
        tree_size(&fs::canonicalize(deployed).ok()?)
    });
    Some(Measured {
        source: Some(Source::Flatpak),
        package: Some(name),
        size,
    })
}

/// The bytes in the files under `dir`, without following links.
fn tree_size(dir: &Path) -> Option<u64> {
    let mut total = 0;
    let mut left = vec![dir.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            if kind.is_dir() {
                left.push(entry.path());
            } else if kind.is_file() {
                total += entry.metadata().ok()?.len();
            }
        }
    }
    Some(total)
}

/// File path to package and its installed size.
type Owners = HashMap<String, (String, Option<u64>)>;

fn deb_owners(dpkg: &Path, wanted: &HashSet<&str>) -> Owners {
    let mut owners = Owners::new();
    let Ok(lists) = fs::read_dir(dpkg.join("info")) else {
        return owners;
    };
    for list in lists.flatten() {
        let path = list.path();
        if path.extension().is_none_or(|e| e != "list") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let package = stem.split(':').next().unwrap_or(stem);
        let Ok(files) = fs::read_to_string(&path) else {
            continue;
        };
        for file in files.lines().filter(|l| wanted.contains(l)) {
            owners.insert(file.to_string(), (package.to_string(), None));
        }
    }
    let status = fs::read_to_string(dpkg.join("status")).unwrap_or_default();
    let sizes = deb_sizes(&status);
    for (package, size) in owners.values_mut() {
        *size = sizes.get(package.as_str()).copied();
    }
    owners
}

/// `Installed-Size` is in KiB.
fn deb_sizes(status: &str) -> HashMap<&str, u64> {
    let mut sizes = HashMap::new();
    let mut package = "";
    for line in status.lines() {
        if let Some(name) = line.strip_prefix("Package: ") {
            package = name;
        } else if let Some(size) = line.strip_prefix("Installed-Size: ") {
            if let Ok(kib) = size.trim().parse::<u64>() {
                sizes.insert(package, kib * 1024);
            }
        }
    }
    sizes
}

fn rpm_owners(wanted: &HashSet<&str>) -> Owners {
    if wanted.is_empty() {
        return Owners::new();
    }
    // Every file of each owning package, so the order of the answers does not matter.
    let query = "[%{FILENAMES}\\t%{=NAME}\\t%{=SIZE}\\n]";
    let output = Command::new("rpm")
        .args(["-qf", "--qf", query])
        .args(wanted.iter())
        .output();
    match output {
        // It fails when any one file has no owner, and still answers for the rest.
        Ok(output) => rpm_parse(&String::from_utf8_lossy(&output.stdout), wanted),
        Err(_) => Owners::new(),
    }
}

fn rpm_parse(output: &str, wanted: &HashSet<&str>) -> Owners {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let (file, name) = (parts.next()?, parts.next()?);
            let size = parts.next()?.parse().ok();
            wanted
                .contains(file)
                .then(|| (file.to_string(), (name.to_string(), size)))
        })
        .collect()
}

/// When each application was last running or focused, as GNOME Shell notes it. An app that
/// is missing may still have been used: GNOME forgets little-used ones after a week, and
/// notes nothing while usage history is off.
pub fn last_opened(state: &str) -> HashMap<String, u64> {
    state
        .split("<application ")
        .skip(1)
        .filter_map(|element| {
            let element = element.split('>').next()?;
            let attribute = |name: &str| {
                let from = element.find(&format!("{name}=\""))? + name.len() + 2;
                let to = from + element[from..].find('"')?;
                Some(&element[from..to])
            };
            let id = attribute("id")?
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            let seen = attribute("last-seen")?.parse().ok()?;
            Some((id, seen))
        })
        .collect()
}

/// What GNOME has noted, or nothing when the user has usage history off.
pub fn session_last_opened() -> HashMap<String, u64> {
    const SCHEMA: &str = "org.gnome.desktop.privacy";
    let schema = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(SCHEMA, true));
    if schema.is_none_or(|_| !gio::Settings::new(SCHEMA).boolean("remember-app-usage")) {
        return HashMap::new();
    }
    let path = glib::user_data_dir().join("gnome-shell/application_state");
    last_opened(&fs::read_to_string(path).unwrap_or_default())
}

/// How to get a store to show one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Store {
    /// A link for whatever handles `snap:`, which is App Center on Ubuntu.
    Link(String),
    /// Arguments for `gnome-software`.
    Software(String),
}

/// The store that can show this app, so it can be taken off there; `None` if none can.
pub fn store(app: &App, snap_links: bool, software: bool) -> Option<Store> {
    let package = app.package.as_deref()?;
    match app.source? {
        Source::Snap if snap_links => Some(Store::Link(format!("snap://{package}"))),
        Source::Snap | Source::Flatpak => {
            software.then(|| Store::Software(format!("--details={}", app.id)))
        }
        Source::Deb | Source::Rpm => {
            software.then(|| Store::Software(format!("--details-pkg={package}")))
        }
    }
}

/// Why a deb, RPM or Flatpak app has no Uninstall button, where that could look broken.
pub fn why_no_store(app: &App, snap_links: bool, software: bool) -> Option<&'static str> {
    let listed = app.package.is_some() && app.source.is_some_and(|s| s != Source::Snap);
    if !listed || store(app, snap_links, software).is_some() {
        None
    } else if snap_links {
        Some("No Uninstall here: App Center only shows snaps. With GNOME Software installed, the button appears.")
    } else {
        Some("No Uninstall here: no app store can show this one. With GNOME Software installed, the button appears.")
    }
}

/// Apps and the space they take: each package counted once, and only those with a size.
pub fn totals(apps: &[App]) -> (usize, usize, u64) {
    let mut seen = HashSet::new();
    let sized = apps.iter().filter(|a| a.size.is_some()).count();
    let bytes = apps
        .iter()
        .filter(|a| a.package.is_none() || seen.insert((a.source.map(Source::name), &a.package)))
        .filter_map(|a| a.size)
        .sum();
    (apps.len(), sized, bytes)
}

/// Largest first, then by name; unknown sizes last.
pub fn sort(apps: &mut [App]) {
    apps.sort_by_cached_key(|a| (std::cmp::Reverse(a.size), a.name.to_lowercase()));
}

/// Whether the filter's text is in the name, the description or the package.
pub fn matches(app: &App, filter: &str) -> bool {
    let filter = filter.trim().to_lowercase();
    [
        &app.name,
        &app.description,
        app.package.as_ref().unwrap_or(&app.name),
    ]
    .iter()
    .any(|text| text.to_lowercase().contains(&filter))
}

/// "Today", "3 days ago".
pub fn ago(seen: u64, now: u64) -> String {
    match now.saturating_sub(seen) / 86_400 {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        days => format!("{days} days ago"),
    }
}

/// Unused long enough to point out.
pub fn stale(seen: u64, now: u64) -> bool {
    now.saturating_sub(seen) > 30 * 86_400
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let root =
                std::env::temp_dir().join(format!("perch-catalog-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Temp(root)
        }

        fn write(&self, file: &str, bytes: usize) -> PathBuf {
            let path = self.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, vec![b'x'; bytes]).unwrap();
            path
        }

        fn link(&self, target: &str, link: &str) {
            let link = self.0.join(link);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(target, link).unwrap();
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_deb_is_found_by_its_file_list() {
        let t = Temp::new("deb");
        fs::create_dir_all(t.0.join("info")).unwrap();
        fs::write(
            t.0.join("info/gimp:amd64.list"),
            "/usr/share\n/usr/share/applications/gimp.desktop\n",
        )
        .unwrap();
        fs::write(t.0.join("info/gimp:amd64.md5sums"), "no").unwrap();
        fs::write(
            t.0.join("status"),
            "Package: a\nInstalled-Size: 1\n\nPackage: gimp\nStatus: x\nInstalled-Size: 20\n",
        )
        .unwrap();
        let wanted = HashSet::from(["/usr/share/applications/gimp.desktop", "/home/x.desktop"]);
        let owners = deb_owners(&t.0, &wanted);
        assert_eq!(owners.len(), 1);
        assert_eq!(
            owners["/usr/share/applications/gimp.desktop"],
            ("gimp".to_string(), Some(20 * 1024))
        );
    }

    #[test]
    fn rpm_answers_are_matched_by_file() {
        let wanted = HashSet::from(["/a.desktop"]);
        let output = "file /b.desktop is not owned by any package\n/usr/bin/a\ta\t5\n\
                      /a.desktop\ta\t5\n";
        let owners = rpm_parse(output, &wanted);
        assert_eq!(owners["/a.desktop"], ("a".to_string(), Some(5)));
        assert_eq!(owners.len(), 1);
    }

    #[test]
    fn a_snap_is_as_big_as_its_current_image() {
        let t = Temp::new("snap");
        t.write("var/lib/snapd/snaps/slack_42.snap", 100);
        t.write("var/lib/snapd/snaps/slack_41.snap", 7);
        t.link("42", "snap/slack/current");
        let found = Found {
            path: Path::new(SNAP_APPS).join("slack_slack.desktop"),
            ..Found::default()
        };
        assert_eq!(
            snap(&found, &t.0),
            Measured {
                source: Some(Source::Snap),
                package: Some("slack".into()),
                size: Some(100),
            }
        );
    }

    #[test]
    fn a_flatpak_is_as_big_as_its_deployed_files() {
        let t = Temp::new("flatpak");
        t.write("flatpak/app/org.x.A/x86_64/stable/abc/files/bin/a", 30);
        t.write("flatpak/app/org.x.A/x86_64/stable/abc/metadata", 2);
        t.link("x86_64/stable", "flatpak/app/org.x.A/current");
        t.link("abc", "flatpak/app/org.x.A/x86_64/stable/active");
        let found = Found {
            id: "org.x.A.desktop".into(),
            path: t
                .0
                .join("flatpak/exports/share/applications/org.x.A.desktop"),
            ..Found::default()
        };
        let measured = flatpak(&found).unwrap();
        assert_eq!(measured.size, Some(32));
        assert_eq!(measured.package.as_deref(), Some("org.x.A"));
        let other = Found {
            path: "/usr/share/applications/a.desktop".into(),
            ..Found::default()
        };
        assert_eq!(flatpak(&other), None);
    }

    #[test]
    fn last_seen_is_read_from_the_shells_notes() {
        let state = "<?xml version=\"1.0\"?>\n<application-state>\n  <context id=\"\">\n    \
                     <application id=\"a&amp;b.desktop\" score=\"1.5\" last-seen=\"1700000000\"/>\n    \
                     <application id=\"c.desktop\" score=\"2\"/>\n  </context>\n</application-state>\n";
        assert_eq!(
            last_opened(state),
            HashMap::from([("a&b.desktop".to_string(), 1_700_000_000)])
        );
        assert_eq!(ago(1000, 1000 + 86_400 * 3), "3 days ago");
        assert_eq!(ago(1000, 1000), "Today");
        assert!(stale(0, 86_400 * 31));
    }

    fn app(source: Option<Source>, package: Option<&str>) -> App {
        App {
            id: "a.desktop".into(),
            source,
            package: package.map(Into::into),
            ..App::default()
        }
    }

    #[test]
    fn a_missing_uninstall_button_is_explained() {
        let why = |source, snap_links, software| {
            why_no_store(&app(Some(source), Some("demo")), snap_links, software)
        };
        for source in [Source::Deb, Source::Rpm, Source::Flatpak] {
            assert!(why(source, true, false).unwrap().contains("App Center"));
            assert!(why(source, false, false).is_some());
            assert_eq!(why(source, true, true), None);
        }
        assert_eq!(why(Source::Snap, true, false), None);
        assert_eq!(why_no_store(&app(None, None), true, false), None);
    }

    #[test]
    fn a_store_is_offered_only_when_one_can_show_the_app() {
        let deb = app(Some(Source::Deb), Some("a"));
        assert_eq!(store(&deb, true, false), None);
        assert_eq!(
            store(&deb, true, true),
            Some(Store::Software("--details-pkg=a".into()))
        );
        let snapped = app(Some(Source::Snap), Some("a"));
        assert_eq!(
            store(&snapped, true, false),
            Some(Store::Link("snap://a".into()))
        );
        assert_eq!(store(&snapped, false, false), None);
        let flat = app(Some(Source::Flatpak), Some("org.x.A"));
        assert_eq!(
            store(&flat, true, true),
            Some(Store::Software("--details=a.desktop".into()))
        );
        assert_eq!(store(&app(None, None), true, true), None);
    }

    #[test]
    fn a_package_is_counted_once_and_unknown_sizes_sort_last() {
        let app = |name: &str, package: &str, size| App {
            name: name.into(),
            source: Some(Source::Deb),
            package: Some(package.into()),
            size,
            ..App::default()
        };
        let mut apps = [
            app("b", "p", Some(5)),
            app("none", "q", None),
            app("a", "p", Some(5)),
            app("big", "r", Some(9)),
        ];
        assert_eq!(totals(&apps), (4, 3, 14));
        sort(&mut apps);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["big", "a", "b", "none"]);
        assert!(matches(&apps[0], " BI "));
        assert!(matches(&apps[1], "p"));
        assert!(!matches(&apps[0], "zz"));
    }
}
