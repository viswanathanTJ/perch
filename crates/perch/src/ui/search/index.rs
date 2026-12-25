//! What Ctrl+K can find, and the order it offers it in.
use crate::format;
use crate::model::Page;
use perch_proto::{App, AppList};

/// Where a result leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Page(&'static str),
    /// `"pid:start"` of the app's root process.
    Running(String),
    /// `"pid:start"` of one process.
    Process(String),
    /// `off`, `30`, `60`, `120` or `on`.
    Awake(&'static str),
    EditCards,
    /// A section of Preferences.
    Preferences(&'static str),
    Shortcuts,
    /// An installed application, by desktop id.
    Launch(String),
}

/// Which kinds come first when two match equally well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Page,
    Running,
    Process,
    Action,
    Setting,
    Startup,
    Installed,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub title: String,
    pub detail: String,
    /// More words that find it: a port, a command, what a setting is about.
    pub keywords: String,
    pub icon: String,
    pub kind: Kind,
    pub act: Act,
}

fn item(kind: Kind, title: &str, detail: &str, keywords: &str, icon: &str, act: Act) -> Item {
    Item {
        title: title.into(),
        detail: detail.into(),
        keywords: keywords.into(),
        icon: icon.into(),
        kind,
        act,
    }
}

/// The settings, each leading to the section it is in.
const SETTINGS: [(&str, &str, &str); 17] = [
    (
        "Top bar items",
        "Top bar",
        "show hide icon name position left centre right order style",
    ),
    (
        "Plain numbers in the top bar",
        "Top bar",
        "hide icons names labels",
    ),
    (
        "Network speed units",
        "Top bar",
        "KB MB bits lines decimals",
    ),
    ("Rows in the hover lists", "Top bar", "apps panel count"),
    ("Health ring", "Top bar", "latency bandwidth wifi"),
    ("Refresh interval", "Top bar", "seconds"),
    ("Start Perch at login", "Top bar", "autostart boot"),
    ("Theme", "General", "light dark system"),
    (
        "Background and glass",
        "General",
        "dusk forest ember plain transparency",
    ),
    ("Accent colour", "General", "color"),
    ("Compact mode", "General", "rows dense"),
    (
        "Administrator access",
        "General",
        "unlock drive health watts root password advanced",
    ),
    (
        "Colour limits",
        "Rules",
        "color amber red cpu ram swap disk latency",
    ),
    ("Internet health check", "Rules", "probe server dns ping"),
    ("Confirm before stopping", "Rules", "sure kill"),
    ("Protected apps", "Rules", "never stop"),
    ("Idle and unused apps", "Rules", "ignore list age cpu"),
];

/// Everything that is always there.
pub fn fixed() -> Vec<Item> {
    let mut items: Vec<Item> = Page::ALL
        .into_iter()
        .map(|page| {
            item(
                Kind::Page,
                page.title(),
                "Page",
                "",
                &page.icon(),
                Act::Page(page.name()),
            )
        })
        .collect();
    let awake = [
        ("off", "Let the laptop sleep"),
        ("30", "Keep awake: 30 min"),
        ("60", "Keep awake: 1 hour"),
        ("120", "Keep awake: 2 hours"),
        ("on", "Keep awake until I turn it off"),
    ];
    items.extend(awake.map(|(choice, title)| {
        item(
            Kind::Action,
            title,
            "Action",
            "caffeine sleep suspend awake",
            "perch-awake-symbolic",
            Act::Awake(choice),
        )
    }));
    items.push(item(
        Kind::Action,
        "Edit cards",
        "Action",
        "overview layout order",
        "document-edit-symbolic",
        Act::EditCards,
    ));
    items.push(item(
        Kind::Action,
        "Preferences",
        "Action",
        "settings options",
        "emblem-system-symbolic",
        Act::Preferences("Top bar"),
    ));
    items.push(item(
        Kind::Action,
        "Keyboard shortcuts",
        "Action",
        "keys help",
        "preferences-desktop-keyboard-shortcuts-symbolic",
        Act::Shortcuts,
    ));
    items.extend(SETTINGS.map(|(title, section, words)| {
        item(
            Kind::Setting,
            title,
            &format!("Setting in {section}"),
            words,
            "emblem-system-symbolic",
            Act::Preferences(section),
        )
    }));
    items
}

/// The process the others descend from.
fn root(app: &App) -> Option<String> {
    let inside = |pid: u32| app.processes.iter().any(|p| p.id.pid == pid);
    app.processes
        .iter()
        .find(|p| !inside(p.ppid))
        .or(app.processes.first())
        .map(|p| p.id.into())
}

/// The running apps, found by name, port or command.
pub fn running(apps: &AppList) -> Vec<Item> {
    apps.apps
        .iter()
        .filter_map(|app| {
            let id = root(app)?;
            let memory: u64 = app.processes.iter().map(|p| p.rss + p.swap).sum();
            let ports: Vec<String> = app.ports.iter().map(u16::to_string).collect();
            let mut detail = format::bytes(memory);
            if !ports.is_empty() {
                detail = format!("{detail}, port {}", ports.join(", "));
            }
            let mut words: Vec<&str> = Vec::new();
            for process in &app.processes {
                words.extend([process.name.as_str(), process.command.as_str()]);
            }
            let ports = ports.iter().map(|p| format!(":{p}"));
            let keywords = ports.chain(words.iter().map(|w| w.to_string()));
            Some(item(
                Kind::Running,
                &app.name,
                &detail,
                &keywords.collect::<Vec<_>>().join(" "),
                "application-x-executable-symbolic",
                Act::Running(id),
            ))
        })
        .collect()
}

/// Every process, found by its exact PID and nothing else: names are the apps' job.
pub fn processes(apps: &AppList) -> Vec<Item> {
    apps.apps
        .iter()
        .flat_map(|app| {
            app.processes.iter().map(|process| {
                let pid = process.id.pid.to_string();
                item(
                    Kind::Process,
                    &process.name,
                    &format!("PID {pid}, {}", app.name),
                    &pid,
                    "application-x-executable-symbolic",
                    Act::Process(process.id.into()),
                )
            })
        })
        .collect()
}

/// An entry of the Startup page.
pub fn startup(name: &str, on: bool) -> Item {
    let detail = if on {
        "Starts at login"
    } else {
        "Does not start at login"
    };
    item(
        Kind::Startup,
        name,
        detail,
        "startup autostart boot",
        "perch-startup-symbolic",
        Act::Page(Page::Startup.name()),
    )
}

/// An installed application, to open.
pub fn installed(name: &str, id: &str, description: &str) -> Item {
    item(
        Kind::Installed,
        name,
        "Open",
        description,
        "system-run-symbolic",
        Act::Launch(id.into()),
    )
}

/// How well one word of the query matches; lower is better.
fn word_score(item: &Item, title: &str, word: &str) -> Option<u8> {
    if item.kind == Kind::Process {
        (item.keywords == word).then_some(0)
    } else if title.starts_with(word) {
        Some(0)
    } else if title.split([' ', '-', '.']).any(|w| w.starts_with(word)) {
        Some(1)
    } else if title.contains(word) {
        Some(2)
    } else {
        let more = format!("{} {}", item.keywords, item.detail).to_lowercase();
        more.contains(word).then_some(3)
    }
}

/// The best `most` items where every word of the query is found. With no query, the first
/// ones as they are.
pub fn search<'a>(items: &'a [Item], query: &str, most: usize) -> Vec<&'a Item> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return items.iter().take(most).collect();
    }
    let mut found: Vec<((u8, Kind), &Item)> = items
        .iter()
        .filter_map(|item| {
            let title = item.title.to_lowercase();
            let mut worst = 0;
            for word in &words {
                worst = worst.max(word_score(item, &title, word)?);
            }
            Some(((worst, item.kind), item))
        })
        .collect();
    // Stable: equal matches stay in the order they were listed.
    found.sort_by_key(|f| f.0);
    found.into_iter().take(most).map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::{ProcId, Process};

    fn process(pid: u32, ppid: u32, command: &str, rss: u64) -> Process {
        Process {
            id: ProcId { pid, start: 7 },
            ppid,
            name: "node".into(),
            command: command.into(),
            cwd: None,
            user: "sam".into(),
            age: 0,
            cpu: 0.0,
            cpu_time: 0,
            threads: 1,
            wakeups: 0.0,
            rss,
            swap: 0,
            io: None,
            net: None,
            gpu: None,
        }
    }

    fn items() -> Vec<Item> {
        let app = App {
            name: "Web server".into(),
            protected: None,
            processes: vec![
                process(11, 10, "node worker.js", 1 << 20),
                process(10, 1, "node server.js --watch", 1 << 20),
            ],
            idle_for: None,
            unused: None,
            ports: vec![3000],
        };
        let mut items = fixed();
        let apps = AppList { apps: vec![app] };
        items.extend(running(&apps));
        items.extend(processes(&apps));
        items.push(startup("Server sync", true));
        items.push(installed(
            "Text Editor",
            "org.gnome.TextEditor.desktop",
            "Edit text",
        ));
        items
    }

    fn titles(query: &str) -> Vec<String> {
        let items = items();
        let found = search(&items, query, 9);
        found.into_iter().map(|i| i.title.clone()).collect()
    }

    #[test]
    fn an_app_is_found_by_port_and_command_and_leads_to_its_root() {
        assert_eq!(titles("3000"), ["Web server"]);
        assert_eq!(titles(":3000"), ["Web server"]);
        assert_eq!(titles("server.js"), ["Web server"]);
        let items = items();
        let found = search(&items, "web", 9);
        assert_eq!(found[0].act, Act::Running("10:7".into()));
        assert_eq!(found[0].detail, "2 MB, port 3000");
    }

    #[test]
    fn only_a_whole_pid_finds_a_process() {
        let items = items();
        let found = search(&items, "11", 9);
        assert_eq!(found[0].act, Act::Process("11:7".into()));
        assert_eq!(found[0].detail, "PID 11, Web server");
        for query in ["1", "node"] {
            let found = search(&items, query, 50);
            assert!(found.iter().all(|i| i.kind != Kind::Process), "{query}");
        }
    }

    #[test]
    fn a_title_beats_a_keyword_and_every_word_must_match() {
        assert_eq!(
            titles("serv"),
            ["Server sync", "Web server", "Internet health check"]
        );
        assert_eq!(titles("keep 1 hour"), ["Keep awake: 1 hour"]);
        assert_eq!(titles("dark"), ["Theme"]);
        assert!(titles("zzz").is_empty());
    }

    #[test]
    fn nothing_typed_offers_the_pages_first() {
        let all = titles("");
        assert_eq!(all.len(), 9);
        assert_eq!(
            &all[..3],
            Page::ALL[..3].iter().map(|p| p.title()).collect::<Vec<_>>()
        );
    }
}
