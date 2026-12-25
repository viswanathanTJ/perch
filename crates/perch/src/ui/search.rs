//! The Ctrl+K search: type, pick with the arrows, Enter.
//!
//! Results act through the window's actions: `win.page` (a page's name), `win.show-app`
//! (`"pid:start"` of an app's root process), `win.awake` (`off`, `30`, `60`, `120`, `on`),
//! `win.show-process` (`"pid:start"`), `win.edit-cards` and `win.preferences`.
//! `Window::running_apps` lists what runs now.
mod index;

use super::installed::{self, catalog};
use super::startup::{autostart, rows};
use super::Window;
use adw::prelude::*;
use gtk::{gdk, glib};
use index::{Act, Item};
use std::cell::RefCell;
use std::rc::Rc;

const NAME: &str = "perch-search";
const MOST: usize = 9;

fn items(window: &Rc<Window>) -> Vec<Item> {
    let listed = window.listed_pages();
    let mut items = index::fixed();
    items.retain(|i| match i.act {
        Act::Page(name) => listed.iter().any(|p| p.name() == name),
        _ => true,
    });
    let apps = window.running_apps();
    let mut running = index::running(&apps);
    running.sort_by_cached_key(|i| i.title.to_lowercase());
    items.extend(running);
    items.extend(index::processes(&apps));
    let entries = autostart::list(&autostart::Places::of_session());
    items.extend(entries.iter().map(|e| index::startup(&e.name, e.on)));
    let mut apps = catalog::scan().0;
    apps.sort_by_cached_key(|a| a.name.to_lowercase());
    items.extend(
        apps.iter()
            .map(|a| index::installed(&a.name, &a.id, &a.description)),
    );
    items
}

fn run(window: &Rc<Window>, act: &Act) {
    let action = |name: &str, target: Option<&str>| {
        let target = target.map(|t| t.to_variant());
        WidgetExt::activate_action(&window.window, name, target.as_ref())
    };
    let done = match act {
        Act::Page(name) => action("win.page", Some(name)),
        // Until the Apps page can show one app, its page is as near as it gets.
        Act::Running(id) => {
            action("win.show-app", Some(id)).or_else(|_| action("win.page", Some("apps")))
        }
        Act::Process(id) => {
            action("win.show-process", Some(id)).or_else(|_| action("win.page", Some("procs")))
        }
        Act::Awake(choice) => action("win.awake", Some(choice)),
        Act::EditCards => action("win.edit-cards", None),
        Act::Shortcuts => action("win.show-help-overlay", None),
        Act::Preferences(section) => {
            window.show_preferences_at(section);
            Ok(())
        }
        Act::Launch(id) => {
            installed::open(window, id);
            Ok(())
        }
    };
    if done.is_err() {
        window.toast("That is not available");
    }
}

fn result_row(item: &Item) -> gtk::ListBoxRow {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    line.append(&gtk::Image::from_icon_name(&item.icon));
    let title = rows::text(&item.title);
    title.set_hexpand(true);
    line.append(&title);
    let detail = gtk::Label::new(Some(&item.detail));
    detail.add_css_class("glass-dim");
    detail.add_css_class("numeric");
    line.append(&detail);
    // The keyboard stays in the entry; the selection shows where Enter goes.
    let row = gtk::ListBoxRow::builder()
        .child(&line)
        .focusable(false)
        .build();
    rows::name_it(&row, &format!("{}, {}", item.title, item.detail));
    row
}

/// The next selected row, going round at either end.
fn step(selected: Option<i32>, by: i32, count: i32) -> Option<i32> {
    (count > 0).then(|| (selected.unwrap_or(0) + by).rem_euclid(count))
}

pub fn open(window: &Rc<Window>) {
    let showing = window.window.visible_dialog();
    if showing.is_some_and(|d| d.widget_name() == NAME) {
        return;
    }
    let items = Rc::new(items(window));
    // What the rows stand for, in their order.
    let found: Rc<RefCell<Vec<usize>>> = Rc::default();

    let entry = gtk::SearchEntry::builder()
        .placeholder_text("App, page, port or action")
        .build();
    rows::name_it(&entry, "Search everything");
    entry.add_css_class("search-entry");
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Browse);
    list.add_css_class("search-results");
    list.add_css_class("card");
    rows::name_it(&list, "Results");
    let none = gtk::Label::new(Some(
        "Nothing matches. Try an app name or a port such as 3000.",
    ));
    none.add_css_class("glass-dim");
    none.set_wrap(true);
    none.set_margin_top(18);
    none.set_margin_bottom(18);
    list.set_placeholder(Some(&none));

    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.add_css_class("search-body");
    body.add_css_class("perch-sheet");
    body.append(&entry);
    body.append(&list);
    let dialog = adw::Dialog::builder()
        .title("Search")
        .content_width(600)
        .child(&body)
        .build();
    dialog.set_widget_name(NAME);
    dialog.set_focus(Some(&entry));

    let select = {
        let (entry, list) = (entry.downgrade(), list.downgrade());
        move |at: i32| {
            let (Some(entry), Some(list)) = (entry.upgrade(), list.upgrade()) else {
                return;
            };
            if let Some(row) = list.row_at_index(at) {
                list.select_row(Some(&row));
                entry.update_relation(&[gtk::accessible::Relation::ActiveDescendant(
                    row.upcast_ref(),
                )]);
            }
        }
    };
    let fill = {
        let (items, found, list) = (items.clone(), found.clone(), list.downgrade());
        let select = select.clone();
        // What the rows answer, so that asking again keeps the chosen one.
        let answered: RefCell<Option<String>> = RefCell::default();
        move |query: &str| {
            let Some(list) = list.upgrade() else { return };
            if answered.replace(Some(query.to_string())).as_deref() == Some(query) {
                return;
            }
            list.remove_all();
            let matches = index::search(&items, query, MOST);
            let at = matches
                .iter()
                .filter_map(|m| items.iter().position(|i| std::ptr::eq(i, *m)))
                .collect();
            for item in matches {
                list.append(&result_row(item));
            }
            found.replace(at);
            select(0);
        }
    };
    fill("");
    entry.connect_search_changed(move |e| fill(&e.text()));

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (results, count, moved) = (list.downgrade(), found.clone(), select.clone());
    let typed = entry.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        let by = match key {
            gdk::Key::Down => 1,
            gdk::Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        // The entry waits a moment before searching; the arrows must not.
        if let Some(entry) = typed.upgrade() {
            entry.emit_by_name::<()>("search-changed", &[]);
        }
        if let Some(list) = results.upgrade() {
            let selected = list.selected_row().map(|r| r.index());
            if let Some(next) = step(selected, by, count.borrow().len() as i32) {
                moved(next);
            }
        }
        glib::Propagation::Stop
    });
    entry.add_controller(keys);

    let (weak, closing) = (window.weak(), dialog.downgrade());
    list.connect_row_activated(move |_, row| {
        let at = found.borrow().get(row.index() as usize).copied();
        let (Some(window), Some(item)) = (weak.upgrade(), at.and_then(|i| items.get(i))) else {
            return;
        };
        let act = item.act.clone();
        if let Some(dialog) = closing.upgrade() {
            // The dialog hands the keyboard back first, so the result can take it.
            dialog.force_close();
        }
        glib::idle_add_local_once(move || run(&window, &act));
    });
    let results = list.downgrade();
    entry.connect_activate(move |entry| {
        // A keystroke not yet searched for must not open the previous first result.
        entry.emit_by_name::<()>("search-changed", &[]);
        let Some(list) = results.upgrade() else {
            return;
        };
        if let Some(row) = list.selected_row() {
            list.emit_by_name::<()>("row-activated", &[&row]);
        }
    });
    let closing = dialog.downgrade();
    entry.connect_stop_search(move |_| {
        if let Some(dialog) = closing.upgrade() {
            dialog.close();
        }
    });
    dialog.present(Some(&window.window));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selection_goes_round() {
        assert_eq!(step(Some(0), -1, 3), Some(2));
        assert_eq!(step(Some(2), 1, 3), Some(0));
        assert_eq!(step(None, 1, 3), Some(1));
        assert_eq!(step(None, 1, 0), None);
    }
}
