//! The Startup page: what starts when the user logs in, and a switch for each.
pub(super) mod autostart;
pub(super) mod rows;

use super::card::Card;
use super::installed::catalog;
use super::Window;
use crate::format;
use adw::prelude::*;
use autostart::{Entry, Places};
use gtk::gio;
use rows::Column;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const COLUMNS: [Column; 4] = [
    Column::new("Name", 230),
    Column::wide("What it does", 120),
    Column::end("Memory", 90),
    Column::end("Starts", 60),
];

pub struct Startup {
    pub widget: gtk::Widget,
    page: Rc<Inner>,
}

struct Inner {
    /// For toasts and settings.
    window: Weak<Window>,
    places: Places,
    card: Card,
    list: gtk::ListBox,
    /// Perch is first, and its switch is the setting.
    perch: gtk::Switch,
    perch_memory: gtk::Label,
    entries: RefCell<Vec<Shown>>,
    syncing: Cell<bool>,
}

struct Shown {
    entry: Entry,
    row: gtk::ListBoxRow,
    /// What goes with it while it is off.
    warning: gtk::Label,
    switch: gtk::Switch,
    memory: gtk::Label,
}

/// A desktop file's `Icon`. Asked for with a fallback in the same list, GTK would take the
/// theme's fallback over an application's own icon in `hicolor`.
fn icon(name: Option<&str>) -> gio::Icon {
    let theme = gtk::gdk::Display::default().map(|d| gtk::IconTheme::for_display(&d));
    match name {
        Some(path) if path.starts_with('/') => {
            gio::FileIcon::new(&gio::File::for_path(path)).upcast()
        }
        Some(name) if theme.is_some_and(|t| t.has_icon(name)) => {
            gio::ThemedIcon::new(name).upcast()
        }
        _ => gio::ThemedIcon::new("application-x-executable").upcast(),
    }
}

/// What goes with an entry that is off, by the daemon's reason for protecting what it
/// runs. The daemon keeps the list of which programs those are.
const LOSSES: [(&str, &str); 3] = [
    (
        "VPN client",
        "Off at login: the VPN may not connect until you open it yourself.",
    ),
    (
        "security software",
        "Off at login: its protection may not run until you start it yourself.",
    ),
    (
        "keyring",
        "Off at login: saved passwords and keys may no longer unlock by themselves.",
    ),
];

fn loss(reason: &str) -> Option<&'static str> {
    LOSSES.iter().find(|(r, _)| *r == reason).map(|(_, l)| *l)
}

/// Why the daemon protects what this entry starts, if losing it is worth a word.
fn protected_as<'a>(apps: &'a perch_proto::AppList, entry: &Entry) -> Option<&'a str> {
    apps.apps.iter().find_map(|app| {
        let reason = app.protected.as_deref().filter(|r| loss(r).is_some())?;
        let is_it = |p: &perch_proto::Process| {
            let home = entry.home.as_deref();
            runs(p, &[&entry.program]) || home.is_some_and(|h| p.command.starts_with(h))
        };
        app.processes.iter().any(is_it).then_some(reason)
    })
}

/// Whether the process is one of these programs, by name or by command.
fn runs(process: &perch_proto::Process, programs: &[&str]) -> bool {
    let command = process.command.split_whitespace().next();
    let command = command.unwrap_or_default().rsplit('/').next();
    // Every script's entry would otherwise claim every interpreter.
    let mut wanted = programs.iter().filter(|n| !autostart::says_nothing(n));
    wanted.any(|&n| command == Some(n) || process.name == n)
}

/// What the running processes of this program take, by name or by command.
fn memory_of(apps: &perch_proto::AppList, programs: &[&str]) -> Option<u64> {
    let bytes: u64 = apps
        .apps
        .iter()
        .filter(|app| app.processes.iter().any(|p| runs(p, programs)))
        .flat_map(|app| &app.processes)
        .map(|p| p.rss + p.swap)
        .sum();
    (bytes > 0).then_some(bytes)
}

impl Startup {
    /// `window` is for toasts and settings.
    pub fn new(window: Weak<Window>) -> Startup {
        let card = Card::new("Starts when you log in");
        let add = gtk::Button::new();
        add.add_css_class("glass-btn");
        add.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("list-add-symbolic")
                .label("Add an app")
                .build(),
        ));
        card.tools.append(&add);
        let list = rows::list("Apps that start at login");
        card.append(&rows::table(&COLUMNS, &list));

        let perch = gtk::Switch::new();
        rows::name_it(&perch, "Start Perch at login");
        let perch_memory = rows::text("");
        let page = Rc::new(Inner {
            window,
            places: Places::of_session(),
            card,
            list,
            perch,
            perch_memory,
            entries: Default::default(),
            syncing: Default::default(),
        });

        let weak = Rc::downgrade(&page);
        page.perch.connect_active_notify(move |switch| {
            let Some(page) = weak.upgrade().filter(|p| !p.syncing.get()) else {
                return;
            };
            if let Some(window) = page.window.upgrade() {
                let on = switch.is_active();
                window.edit_config(|c| c.start_at_login = on);
                page.summarise();
            }
        });
        // Enter on a row is a press of its switch.
        let weak = Rc::downgrade(&page);
        page.list.connect_row_activated(move |_, row| {
            let Some(page) = weak.upgrade() else { return };
            let switch = match (row.index() as usize).checked_sub(1) {
                None => Some(page.perch.clone()),
                Some(i) => page.entries.borrow().get(i).map(|s| s.switch.clone()),
            };
            if let Some(switch) = switch.filter(|s| s.is_sensitive()) {
                switch.set_active(!switch.is_active());
            }
        });
        let weak = Rc::downgrade(&page);
        add.connect_clicked(move |button| {
            if let Some(page) = weak.upgrade() {
                choose(&page, button);
            }
        });
        Startup {
            widget: page.card.widget.clone().upcast(),
            page,
        }
    }

    /// Called each time the page comes on screen.
    pub fn shown(&self) {
        self.page.reload();
        self.sync_perch();
    }

    /// The setting may have been changed elsewhere.
    pub fn sync_perch(&self) {
        let page = &self.page;
        let on = page.window.upgrade().and_then(|w| w.login_setting());
        page.syncing.set(true);
        page.perch.set_sensitive(on.is_some());
        page.perch.set_active(on == Some(true));
        page.syncing.set(false);
        page.summarise();
    }
}

impl Inner {
    /// Reads the entries again. The rows are only rebuilt when the set of them changes, so
    /// a switch keeps the keyboard.
    fn reload(self: &Rc<Self>) {
        let entries = autostart::list(&self.places);
        let same = {
            let shown = self.entries.borrow();
            !shown.is_empty()
                && shown.len() == entries.len()
                && shown
                    .iter()
                    .zip(&entries)
                    .all(|(s, e)| s.entry.file == e.file)
        };
        if !same {
            self.build(&entries);
        }
        let apps = self.window.upgrade().map(|w| w.running_apps());
        let apps = apps.unwrap_or_default();
        let memory = |programs: &[&str]| {
            memory_of(&apps, programs)
                .map(format::bytes)
                .unwrap_or_default()
        };
        self.perch_memory.set_label(&memory(&["perch", "perchd"]));
        self.syncing.set(true);
        for (shown, entry) in self.entries.borrow_mut().iter_mut().zip(entries) {
            shown.memory.set_label(&memory(&[&entry.program]));
            shown.switch.set_active(entry.on);
            let why = (!entry.on).then(|| {
                let kept = autostart::remembered(&self.places, &entry.file);
                protected_as(&apps, &entry)
                    .and_then(loss)
                    .or_else(|| kept.as_deref().and_then(loss))
            });
            let why = why.flatten();
            shown.warning.set_label(why.unwrap_or_default());
            shown.warning.set_visible(why.is_some());
            let said = [Some(entry.name.as_str()), Some(entry.about.as_str()), why];
            let said: Vec<&str> = said.into_iter().flatten().collect();
            rows::name_it(&shown.row, &said.join(", "));
            shown.entry = entry;
        }
        self.syncing.set(false);
        self.summarise();
    }

    fn build(self: &Rc<Self>, entries: &[Entry]) {
        self.list.remove_all();
        // The labels and switch of Perch's row outlive a rebuild.
        for widget in [
            self.perch.upcast_ref::<gtk::Widget>(),
            self.perch_memory.upcast_ref(),
        ] {
            if let Some(parent) = widget.parent().and_downcast::<gtk::Box>() {
                parent.remove(widget);
            }
        }
        let perch = rows::row(
            &COLUMNS,
            [
                rows::named(&icon(Some(perch_proto::APP_ID)), "Perch").upcast_ref(),
                rows::dim("Top bar and this window").upcast_ref(),
                self.perch_memory.upcast_ref(),
                self.perch.upcast_ref(),
            ],
        );
        rows::name_it(&perch, "Perch, top bar and this window");
        self.list.append(&perch);

        let shown = entries
            .iter()
            .map(|entry| {
                let switch = gtk::Switch::new();
                rows::name_it(&switch, &format!("Start {} at login", entry.name));
                let memory = rows::text("");
                let row = rows::row(
                    &COLUMNS,
                    [
                        rows::named(&icon(entry.icon.as_deref()), &entry.name).upcast_ref(),
                        rows::dim(&entry.about).upcast_ref(),
                        memory.upcast_ref(),
                        switch.upcast_ref(),
                    ],
                );
                let warning = rows::warning();
                rows::add_below(&row, &warning);
                self.list.append(&row);
                let weak = Rc::downgrade(self);
                let (file, name) = (entry.file.clone(), entry.name.clone());
                switch.connect_active_notify(move |switch| {
                    if let Some(page) = weak.upgrade().filter(|p| !p.syncing.get()) {
                        page.switch(&file, &name, switch.is_active());
                    }
                });
                Shown {
                    entry: entry.clone(),
                    row,
                    warning,
                    switch,
                    memory,
                }
            })
            .collect();
        self.entries.replace(shown);
    }

    fn switch(self: &Rc<Self>, file: &str, name: &str, on: bool) {
        // Asked while it still runs.
        let apps = self.window.upgrade().map(|w| w.running_apps());
        let apps = apps.unwrap_or_default();
        let entries = self.entries.borrow();
        let entry = entries.iter().find(|s| s.entry.file == file);
        let reason = entry.and_then(|s| protected_as(&apps, &s.entry));
        let kept = autostart::remember(&self.places, file, reason.filter(|_| !on));
        drop(entries);
        let result = autostart::set(&self.places, file, on).and(kept);
        if let (Err(error), Some(window)) = (result, self.window.upgrade()) {
            window.toast(&format!("{name} was not changed: {error}"));
        }
        // What the files say now, which puts a switch back if nothing changed.
        self.reload();
    }

    fn summarise(&self) {
        let entries = self.entries.borrow();
        let on =
            entries.iter().filter(|s| s.entry.on).count() + usize::from(self.perch.is_active());
        self.card.set_sub(&format!(
            "{on} of {} start by themselves. Switching one off does not uninstall it.",
            entries.len() + 1
        ));
    }
}

/// A dialog of the installed apps that do not start by themselves yet.
fn choose(page: &Rc<Inner>, button: &gtk::Button) {
    let on: Vec<String> = page
        .entries
        .borrow()
        .iter()
        .filter(|s| s.entry.on)
        .map(|s| s.entry.file.clone())
        .collect();
    let mut apps = catalog::scan().0;
    apps.retain(|a| a.id != format!("{}.desktop", perch_proto::APP_ID) && !on.contains(&a.id));
    apps.sort_by_cached_key(|a| a.name.to_lowercase());

    let entry = gtk::SearchEntry::builder()
        .placeholder_text("Filter apps")
        .build();
    rows::name_it(&entry, "Filter apps to add");
    let list = rows::list("Installed apps");
    list.add_css_class("card");
    for app in &apps {
        let icon = app.icon.clone().unwrap_or_else(|| icon(None));
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&rows::named(&icon, &app.name)));
        rows::name_it(&row, &app.name);
        list.append(&row);
    }
    let names: Vec<String> = apps.iter().map(|a| a.name.to_lowercase()).collect();
    let typed = entry.clone();
    let shows = move |row: &gtk::ListBoxRow| {
        let filter = typed.text().trim().to_lowercase();
        let name = names.get(row.index() as usize);
        name.is_some_and(|n| n.contains(&filter))
    };
    let filtered = shows.clone();
    list.set_filter_func(move |row| filtered(row));
    let refilter = list.clone();
    entry.connect_search_changed(move |_| refilter.invalidate_filter());

    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    for side in [
        gtk::Widget::set_margin_start,
        gtk::Widget::set_margin_end,
        gtk::Widget::set_margin_bottom,
    ] {
        side(body.upcast_ref(), 12);
    }
    body.append(&entry);
    body.append(&scroller);
    let view = adw::ToolbarView::new();
    view.add_css_class("perch-sheet");
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    let dialog = adw::Dialog::builder()
        .title("Start an app at login")
        .content_width(460)
        .content_height(560)
        .child(&view)
        .build();
    dialog.set_focus(Some(&entry));

    let (weak, closing) = (Rc::downgrade(page), dialog.downgrade());
    list.connect_row_activated(move |_, row| {
        let (Some(page), Some(app)) = (weak.upgrade(), apps.get(row.index() as usize)) else {
            return;
        };
        let added = autostart::add(&page.places, &app.path);
        if let Some(window) = page.window.upgrade() {
            window.toast(&match added {
                Ok(()) => format!("{} will start at login", app.name),
                Err(error) => format!("{} was not added: {error}", app.name),
            });
        }
        page.reload();
        if let Some(dialog) = closing.upgrade() {
            dialog.close();
        }
    });
    // Enter in the filter adds the first app it left.
    let (from, closing) = (list.clone(), dialog.downgrade());
    entry.connect_activate(move |_| {
        let mut at = 0;
        while let Some(row) = from.row_at_index(at) {
            if shows(&row) {
                return from.emit_by_name::<()>("row-activated", &[&row]);
            }
            at += 1;
        }
    });
    entry.connect_stop_search(move |_| {
        if let Some(dialog) = closing.upgrade() {
            dialog.close();
        }
    });
    dialog.present(Some(button));
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::{App, AppList, ProcId, Process};

    fn process(name: &str, command: &str) -> Process {
        Process {
            id: ProcId { pid: 1, start: 1 },
            ppid: 0,
            name: name.into(),
            command: command.into(),
            cwd: None,
            user: "sam".into(),
            age: 0,
            cpu: 0.0,
            cpu_time: 0,
            threads: 1,
            wakeups: 0.0,
            rss: 10,
            swap: 1,
            io: None,
            net: None,
            gpu: None,
        }
    }

    #[test]
    fn a_switched_off_entry_is_warned_of_by_the_daemons_reason() {
        let app = |protected: &str, command: &str| App {
            name: "Tray".into(),
            protected: Some(protected.into()),
            processes: vec![process("tray-ui", command)],
            idle_for: None,
            unused: None,
            ports: Vec::new(),
        };
        let entry = |program: &str, home: Option<&str>| Entry {
            file: "tray.desktop".into(),
            name: "Tray".into(),
            about: String::new(),
            icon: None,
            program: program.into(),
            home: home.map(Into::into),
            on: true,
            system: true,
        };
        let asked = |protected: &str, command: &str, entry: Entry| {
            let apps = AppList {
                apps: vec![app(protected, command)],
            };
            protected_as(&apps, &entry).and_then(loss).is_some()
        };
        let by_name = entry("tray-ui", None);
        assert!(asked("VPN client", "/usr/bin/tray-ui", by_name.clone()));
        // Only the three reasons the owner would miss.
        assert!(!asked("part of the desktop", "/usr/bin/tray-ui", by_name));
        // Started through a script, found by where it is installed.
        let wrapped = entry("start.sh", Some("/opt/vendor/"));
        assert!(asked(
            "security software",
            "/opt/vendor/bin/ui",
            wrapped.clone()
        ));
        assert!(!asked("security software", "/opt/other/bin/ui", wrapped));
    }

    #[test]
    fn memory_is_the_whole_apps_that_run_the_program() {
        let app = App {
            name: "Slack".into(),
            protected: None,
            processes: vec![
                process("slack", "/snap/slack/1/usr/lib/slack/slack --flag"),
                process("chrome_crashpad", "crashpad"),
            ],
            idle_for: None,
            unused: None,
            ports: Vec::new(),
        };
        let apps = AppList { apps: vec![app] };
        assert_eq!(memory_of(&apps, &["slack"]), Some(22));
        assert_eq!(memory_of(&apps, &["slac"]), None);
    }
}
