//! The Installed page: every app with where it came from, its size and when it was last
//! open. Perch opens apps and hands removal to a store; it never removes anything itself.
pub(super) mod catalog;

use super::card::Card;
use super::startup::rows::{self, Column};
use super::Window;
use crate::format;
use adw::prelude::*;
use catalog::{App, Measured, Store};
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

const COLUMNS: [Column; 5] = [
    Column::wide("Name", 190),
    Column::new("From", 70),
    Column::end("Size", 80),
    Column::new("Last opened", 120),
    Column::end("", 190),
];

pub struct Installed {
    pub widget: gtk::Widget,
    page: Rc<Inner>,
}

struct Inner {
    window: Weak<Window>,
    card: Card,
    list: gtk::ListBox,
    filter: gtk::SearchEntry,
    /// In the order of the rows.
    apps: Rc<RefCell<Vec<App>>>,
    /// Kept while the window is open: packages change rarely.
    measured: RefCell<HashMap<String, Measured>>,
    measuring: Cell<bool>,
    /// Whether `snap:` links open somewhere, and whether GNOME Software is here.
    stores: (bool, bool),
}

fn context() -> Option<gdk::AppLaunchContext> {
    gdk::Display::default().map(|d| d.app_launch_context())
}

fn now() -> u64 {
    (glib::real_time() / 1_000_000).max(0) as u64
}

/// Starts the application with this desktop id.
pub(super) fn open(window: &Window, id: &str) {
    let app = gio::AppInfo::all()
        .into_iter()
        .find(|a| a.id().as_deref() == Some(id));
    let started = match &app {
        Some(app) => app.launch(&[], context().as_ref()),
        None => Err(glib::Error::new(
            gio::IOErrorEnum::NotFound,
            "it is not installed any more",
        )),
    };
    if let Err(error) = started {
        let name = app.map_or_else(|| id.to_string(), |a| a.display_name().to_string());
        window.toast(&format!("{name} did not open: {}", error.message()));
    }
}

fn stores() -> (bool, bool) {
    let snap_links = gio::AppInfo::default_for_uri_scheme("snap").is_some();
    let software = glib::find_program_in_path("gnome-software").is_some();
    (snap_links, software)
}

/// Shows the app in the store, where the user can remove it.
fn uninstall(window: &Window, app: &App) {
    let (snap_links, software) = stores();
    let opened = match catalog::store(app, snap_links, software) {
        Some(Store::Link(link)) => match gio::AppInfo::default_for_uri_scheme("snap") {
            Some(store) => store.launch_uris(&[&link], context().as_ref()),
            None => return,
        },
        Some(Store::Software(argument)) => {
            let argv = ["gnome-software".as_ref(), argument.as_ref()];
            gio::Subprocess::newv(&argv, gio::SubprocessFlags::NONE).map(drop)
        }
        None => return,
    };
    if let Err(error) = opened {
        window.toast(&format!("The store did not open: {}", error.message()));
    }
}

fn button(label: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.add_css_class("glass-btn");
    rows::name_it(&button, name);
    button
}

impl Installed {
    /// `window` is for toasts.
    pub fn new(window: Weak<Window>) -> Installed {
        let card = Card::new("Installed apps");
        let filter = gtk::SearchEntry::builder()
            .placeholder_text("Filter apps")
            .build();
        rows::name_it(&filter, "Filter installed apps");
        card.tools.append(&filter);
        let list = rows::list("Installed apps");
        let none = gtk::Label::new(Some("No installed app matches."));
        none.add_css_class("glass-dim");
        none.set_margin_top(18);
        none.set_margin_bottom(18);
        list.set_placeholder(Some(&none));
        card.append(&rows::table(&COLUMNS, &list));

        let page = Rc::new(Inner {
            window,
            card,
            list,
            filter,
            apps: Default::default(),
            measured: Default::default(),
            measuring: Default::default(),
            stores: stores(),
        });

        let (apps, filter) = (page.apps.clone(), page.filter.clone());
        page.list.set_filter_func(move |row| {
            let apps = apps.borrow();
            let app = apps.get(row.index() as usize);
            app.is_some_and(|a| catalog::matches(a, &filter.text()))
        });
        let list = page.list.clone();
        page.filter
            .connect_search_changed(move |_| list.invalidate_filter());
        page.filter.connect_stop_search(|f| f.set_text(""));

        // Enter opens the focused row's app, Delete shows it in the store.
        let weak = Rc::downgrade(&page);
        page.list.connect_row_activated(move |_, row| {
            if let Some(page) = weak.upgrade() {
                page.act(row.index(), |window, app| open(window, &app.id));
            }
        });
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&page);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(page) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let row = page.list.focus_child().and_downcast::<gtk::ListBoxRow>();
            match row.filter(|_| key == gdk::Key::Delete) {
                Some(row) => {
                    let (snap_links, software) = page.stores;
                    page.act(row.index(), |window, app| {
                        match catalog::why_no_store(app, snap_links, software) {
                            Some(why) => window.toast(why),
                            None => uninstall(window, app),
                        }
                    });
                    glib::Propagation::Stop
                }
                None => glib::Propagation::Proceed,
            }
        });
        page.list.add_controller(keys);
        Installed {
            widget: page.card.widget.clone().upcast(),
            page,
        }
    }

    /// Called each time the page comes on screen.
    pub fn shown(&self) {
        let page = &self.page;
        let (mut apps, mut found) = catalog::scan();
        let opened = catalog::session_last_opened();
        for app in &mut apps {
            app.last_opened = opened.get(&app.id).copied();
        }
        found.retain(|f| !page.measured.borrow().contains_key(&f.id));
        let measure = !found.is_empty() && !page.measuring.replace(true);
        page.show(apps);
        if !measure {
            return;
        }
        let weak = Rc::downgrade(page);
        glib::spawn_future_local(async move {
            let measured = gio::spawn_blocking(move || catalog::measure(&found)).await;
            let Some(page) = weak.upgrade() else { return };
            page.measuring.set(false);
            if let Ok(measured) = measured {
                page.measured.borrow_mut().extend(measured);
                let apps = page.apps.borrow().clone();
                page.show(apps);
            }
        });
    }
}

impl Inner {
    fn act(&self, row: i32, then: impl Fn(&Window, &App)) {
        let app = self.apps.borrow().get(row as usize).cloned();
        if let (Some(window), Some(app)) = (self.window.upgrade(), app) {
            then(&window, &app);
        }
    }

    /// Fills in what has been measured, sorts and draws.
    fn show(self: &Rc<Self>, mut apps: Vec<App>) {
        for app in &mut apps {
            if let Some(known) = self.measured.borrow().get(&app.id) {
                app.source = known.source;
                app.package.clone_from(&known.package);
                app.size = known.size;
            }
        }
        catalog::sort(&mut apps);
        let same = |a: &App, b: &App| {
            (&a.id, &a.name, a.source, a.size, a.last_opened)
                == (&b.id, &b.name, b.source, b.size, b.last_opened)
        };
        let unchanged = {
            let shown = self.apps.borrow();
            !shown.is_empty()
                && shown.len() == apps.len()
                && shown.iter().zip(&apps).all(|(a, b)| same(a, b))
        };
        if !unchanged {
            // The keyboard stays on the same app when the order changes under it.
            let focused = self
                .list
                .focus_child()
                .and_downcast::<gtk::ListBoxRow>()
                .and_then(|r| {
                    self.apps
                        .borrow()
                        .get(r.index() as usize)
                        .map(|a| a.id.clone())
                });
            self.list.remove_all();
            self.apps.replace(apps);
            let now = now();
            for app in self.apps.borrow().iter() {
                self.list.append(&self.row(app, now));
            }
            let at = focused.and_then(|id| self.apps.borrow().iter().position(|a| a.id == id));
            if let Some(row) = at.and_then(|i| self.list.row_at_index(i as i32)) {
                row.grab_focus();
            }
        }
        self.summarise();
    }

    fn summarise(&self) {
        let (count, sized, bytes) = catalog::totals(&self.apps.borrow());
        let size = format::bytes(bytes);
        self.card.set_sub(&match sized {
            _ if self.measuring.get() => format!("{count} apps. Working out their sizes…"),
            0 if count == 1 => "1 app.".into(),
            0 => format!("{count} apps."),
            1 if count > 1 => format!("{count} apps. One of them takes {size}. Largest first."),
            1 => format!("1 app takes {size}."),
            n if n == count => format!("{count} apps take {size}. Largest first."),
            n => format!("{count} apps. {n} of them take {size}. Largest first."),
        });
    }

    fn row(self: &Rc<Self>, app: &App, now: u64) -> gtk::ListBoxRow {
        let icon = app
            .icon
            .clone()
            .unwrap_or_else(|| gio::ThemedIcon::new("application-x-executable").upcast());
        let source = app.source.map(|s| s.name()).unwrap_or_default();
        let from = gtk::Label::new(Some(source));
        if app.source.is_some() {
            from.add_css_class("pill");
        }
        let from_cell = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        from_cell.append(&from);
        let size = app.size.map(format::bytes).unwrap_or_default();
        let opened = app.last_opened.map(|seen| catalog::ago(seen, now));
        let opened = opened.unwrap_or_default();
        let last = gtk::Label::new(Some(&opened));
        if app
            .last_opened
            .is_some_and(|seen| catalog::stale(seen, now))
        {
            last.add_css_class("pill");
            last.add_css_class("stale");
        }
        let last_cell = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        last_cell.append(&last);

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let start = button("Open", &format!("Open {}", app.name));
        buttons.append(&start);
        let weak = Rc::downgrade(self);
        let target = app.clone();
        start.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade().and_then(|p| p.window.upgrade()) {
                open(&window, &target.id);
            }
        });
        if catalog::store(app, self.stores.0, self.stores.1).is_some() {
            let remove = button("Uninstall…", &format!("Uninstall {}", app.name));
            remove.set_tooltip_text(Some("Opens the app in the store (Delete)"));
            buttons.append(&remove);
            let weak = Rc::downgrade(self);
            let target = app.clone();
            remove.connect_clicked(move |_| {
                if let Some(window) = weak.upgrade().and_then(|p| p.window.upgrade()) {
                    uninstall(&window, &target);
                }
            });
        }

        let why = catalog::why_no_store(app, self.stores.0, self.stores.1);
        if why.is_some() {
            let note = gtk::Image::from_icon_name("help-about-symbolic");
            note.add_css_class("glass-dim");
            buttons.append(&note);
        }

        let row = rows::row(
            &COLUMNS,
            [
                rows::named(&icon, &app.name).upcast_ref(),
                from_cell.upcast_ref(),
                rows::text(&size).upcast_ref(),
                last_cell.upcast_ref(),
                buttons.upcast_ref(),
            ],
        );
        let spoken = [app.name.as_str(), source, &size, &opened];
        let spoken: Vec<&str> = spoken.into_iter().filter(|s| !s.is_empty()).collect();
        rows::name_it(&row, &spoken.join(", "));
        if let Some(why) = why {
            row.set_tooltip_text(Some(why));
            row.update_property(&[gtk::accessible::Property::Description(why)]);
        }
        row
    }
}
