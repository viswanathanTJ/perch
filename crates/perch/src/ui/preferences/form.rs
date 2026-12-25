//! Controls that write one config field and can show it again.
use crate::settings as logic;
use crate::ui::window::Window;
use adw::prelude::*;
use gtk::{gdk, glib};
use perch_proto::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

type Sync = Box<dyn Fn(&Config)>;

/// Builds controls that write one field and remembers how to show it again.
#[derive(Clone)]
pub(super) struct Form {
    pub(super) window: Weak<Window>,
    pub(super) syncing: Rc<Cell<bool>>,
    pub(super) syncs: Rc<RefCell<Vec<Sync>>>,
}

pub(super) fn name_it(widget: &impl IsA<gtk::Accessible>, name: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(name)]);
}

/// A card row with `control` at its end. The control is the only Tab stop: a row that
/// took one too would swallow the first arrow meant for it.
pub(super) fn row(title: &str, subtitle: &str, control: &impl IsA<gtk::Widget>) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .build();
    control.set_valign(gtk::Align::Center);
    row.add_suffix(control);
    row.set_activatable_widget(Some(control));
    row.set_focusable(false);
    row
}

/// Linked toggles that act as one.
pub(super) fn segments(name: &str, labels: &[&str]) -> (gtk::Box, Vec<gtk::ToggleButton>) {
    let group = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    group.add_css_class("linked");
    group.add_css_class("segmented");
    group.set_valign(gtk::Align::Center);
    let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
    for label in labels {
        let button = gtk::ToggleButton::with_label(label);
        button.set_group(buttons.first());
        name_it(&button, &format!("{name}: {label}"));
        group.append(&button);
        buttons.push(button);
    }
    act_as_one(&group, &buttons);
    (group, buttons)
}

/// Makes a radio group a single Tab stop, where Left and Right choose.
pub(super) fn act_as_one(group: &gtk::Box, buttons: &[gtk::ToggleButton]) {
    for (i, button) in buttons.iter().enumerate() {
        button.set_focusable(i == 0);
        button.connect_active_notify(|button| {
            if button.is_active() {
                only_focusable(button);
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    let all = buttons.to_vec();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        let step: isize = match key {
            gdk::Key::Left | gdk::Key::KP_Left => -1,
            gdk::Key::Right | gdk::Key::KP_Right => 1,
            _ => return glib::Propagation::Proceed,
        };
        let held = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK;
        let Some(from) = all.iter().position(|b| b.has_focus()) else {
            return glib::Propagation::Proceed;
        };
        if modifiers.intersects(held) {
            return glib::Propagation::Proceed;
        }
        if let Some(to) = from.checked_add_signed(step).and_then(|i| all.get(i)) {
            to.set_focusable(true);
            to.grab_focus();
            to.set_active(true);
        }
        // Also at either end, so the arrows never jump out of the group.
        glib::Propagation::Stop
    });
    group.add_controller(keys);
}

/// Keeps the Tab stop on the chosen segment.
fn only_focusable(chosen: &gtk::ToggleButton) {
    let Some(group) = chosen.parent() else { return };
    let mut child = group.first_child();
    while let Some(button) = child {
        child = button.next_sibling();
        button.set_focusable(&button == chosen.upcast_ref::<gtk::Widget>());
    }
}

impl Form {
    pub(super) fn edit(&self, change: impl FnOnce(&mut Config)) {
        if self.syncing.get() {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            window.edit_config(change);
        }
    }

    pub(super) fn on_sync(&self, sync: impl Fn(&Config) + 'static) {
        self.syncs.borrow_mut().push(Box::new(sync));
    }

    pub(super) fn switch(
        &self,
        name: &str,
        get: impl Fn(&Config) -> bool + 'static,
        set: impl Fn(&mut Config, bool) + 'static,
    ) -> gtk::Switch {
        let switch = gtk::Switch::new();
        switch.set_valign(gtk::Align::Center);
        name_it(&switch, name);
        let form = self.clone();
        switch.connect_active_notify(move |s| form.edit(|c| set(c, s.is_active())));
        let shown = switch.clone();
        self.on_sync(move |c| shown.set_active(get(c)));
        switch
    }

    /// A value outside the options leaves them all off and untouched.
    pub(super) fn segmented<T: Copy + PartialEq + 'static>(
        &self,
        name: &str,
        options: &[(T, &str)],
        get: impl Fn(&Config) -> T + 'static,
        set: impl Fn(&mut Config, T) + 'static,
    ) -> gtk::Box {
        let labels: Vec<&str> = options.iter().map(|(_, l)| *l).collect();
        let (group, buttons) = segments(name, &labels);
        let set = Rc::new(set);
        for (button, &(value, _)) in buttons.iter().zip(options) {
            let (form, set) = (self.clone(), set.clone());
            button.connect_toggled(move |b| {
                if b.is_active() {
                    form.edit(|c| set(c, value));
                }
            });
        }
        let values: Vec<T> = options.iter().map(|(v, _)| *v).collect();
        self.on_sync(move |c| {
            let current = get(c);
            for (value, button) in values.iter().zip(&buttons) {
                button.set_active(current == *value);
            }
        });
        group
    }

    pub(super) fn dropdown<T: Copy + PartialOrd + 'static>(
        &self,
        name: &str,
        presets: &'static [T],
        label: fn(T) -> String,
        get: impl Fn(&Config) -> T + 'static,
        set: impl Fn(&mut Config, T) + 'static,
    ) -> gtk::DropDown {
        let model = gtk::StringList::new(&[]);
        let dropdown = gtk::DropDown::new(Some(model.clone()), None::<gtk::Expression>);
        dropdown.set_valign(gtk::Align::Center);
        name_it(&dropdown, name);
        ignore_wheel(dropdown.upcast_ref());
        let values: Rc<RefCell<Vec<T>>> = Rc::default();
        let form = self.clone();
        dropdown.connect_selected_notify({
            let values = values.clone();
            move |d| {
                let value = values.borrow().get(d.selected() as usize).copied();
                if let Some(value) = value {
                    form.edit(|c| set(c, value));
                }
            }
        });
        let shown = dropdown.clone();
        self.on_sync(move |c| {
            let (all, selected) = logic::choices(presets, get(c));
            if *values.borrow() != all {
                let labels: Vec<String> = all.iter().map(|&v| label(v)).collect();
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                values.replace(all);
                model.splice(0, model.n_items(), &labels);
            }
            shown.set_selected(selected as u32);
        });
        dropdown
    }

    pub(super) fn spin(
        &self,
        name: &str,
        (low, high): (f64, f64),
        get: impl Fn(&Config) -> f64 + 'static,
        set: impl Fn(&mut Config, f64) + 'static,
    ) -> gtk::SpinButton {
        let spin = gtk::SpinButton::with_range(low, high, 1.0);
        spin.set_valign(gtk::Align::Center);
        name_it(&spin, name);
        ignore_wheel(spin.upcast_ref());
        let form = self.clone();
        spin.connect_value_changed(move |spin| form.edit(|c| set(c, spin.value())));
        let shown = spin.clone();
        self.on_sync(move |c| shown.set_value(get(c)));
        spin
    }

    /// Applied with the row's button or Enter, never while typing.
    pub(super) fn entry(
        &self,
        title: &str,
        get: fn(&Config) -> &str,
        set: fn(&mut Config, String),
    ) -> adw::EntryRow {
        let row = adw::EntryRow::builder()
            .title(title)
            .show_apply_button(true)
            .build();
        let form = self.clone();
        row.connect_apply(move |row| form.edit(|c| set(c, row.text().trim().to_string())));
        let shown = row.clone();
        // Only overwrite when the stored value moves, so typing is never clobbered.
        let last: RefCell<Option<String>> = RefCell::default();
        self.on_sync(move |c| {
            let value = get(c);
            if last.borrow().as_deref() != Some(value) {
                shown.set_text(value);
                last.replace(Some(value.to_string()));
            }
        });
        row
    }

    pub(super) fn limit(
        &self,
        title: &str,
        unit: &str,
        high: f64,
        get: fn(&Limits) -> Limit,
        set: fn(&mut Limits, Limit),
    ) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(format!("{title}, {unit}"))
            .focusable(false)
            .build();
        for (amber, class, word) in [(true, "amber-text", "amber"), (false, "red-text", "red")] {
            let spin = self.spin(
                &format!("{title} {word} limit"),
                (1.0, high),
                move |c| {
                    let limit = get(&c.limits);
                    if amber {
                        limit.amber
                    } else {
                        limit.red
                    }
                },
                move |c, value| {
                    let mut limit = get(&c.limits);
                    if amber {
                        limit.amber = value;
                    } else {
                        limit.red = value;
                    }
                    set(&mut c.limits, logic::ordered(limit, amber));
                },
            );
            spin.add_css_class(class);
            spin.set_tooltip_text(Some(if amber { "Amber from" } else { "Red from" }));
            row.add_suffix(&spin);
        }
        row
    }

    /// A removable chip per name, and an entry to add one.
    pub(super) fn names(
        &self,
        title: &str,
        get: fn(&Config) -> &Vec<String>,
        get_mut: fn(&mut Config) -> &mut Vec<String>,
    ) -> [gtk::Widget; 2] {
        let chips = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(6)
            .column_spacing(4)
            .row_spacing(4)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .halign(gtk::Align::Start)
            .build();
        name_it(&chips, title);
        let row = adw::PreferencesRow::builder()
            .activatable(false)
            .focusable(false)
            .title(title)
            .child(&chips)
            .build();

        let entry = adw::EntryRow::builder()
            .title(format!("Add to {}", title.to_lowercase()))
            .show_apply_button(true)
            .build();
        let form = self.clone();
        let add = move |entry: &adw::EntryRow| {
            let name = entry.text().trim().to_string();
            if !name.is_empty() {
                entry.set_text("");
                form.edit(|c| {
                    let list = get_mut(c);
                    if !list.contains(&name) {
                        list.push(name);
                    }
                });
            }
        };
        entry.connect_apply(add.clone());
        entry.connect_entry_activated(add);

        let form = self.clone();
        let shown: RefCell<Option<Vec<String>>> = RefCell::default();
        // The chip to focus once a removal has rebuilt them.
        let refocus: Rc<Cell<Option<usize>>> = Rc::default();
        let add_to = entry.clone();
        let row_shown = row.clone();
        self.on_sync(move |c| {
            let names = get(c);
            if shown.borrow().as_ref() == Some(names) {
                return;
            }
            shown.replace(Some(names.clone()));
            chips.remove_all();
            row_shown.set_visible(!names.is_empty());
            let mut removes = Vec::new();
            for (i, name) in names.iter().enumerate() {
                let chip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                chip.add_css_class("chip");
                chip.append(&gtk::Label::new(Some(name)));
                let remove = gtk::Button::from_icon_name("window-close-symbolic");
                remove.add_css_class("flat");
                remove.add_css_class("circular");
                remove.set_tooltip_text(Some("Remove (Delete)"));
                name_it(&remove, &format!("Remove {name}"));
                let (form, name, refocus) = (form.clone(), name.clone(), refocus.clone());
                remove.connect_clicked(move |_| {
                    let (form, name) = (form.clone(), name.clone());
                    refocus.set(Some(i));
                    // Removing the chip rebuilds it, so wait until this click is over.
                    glib::idle_add_local_once(move || {
                        form.edit(|c| get_mut(c).retain(|n| *n != name))
                    });
                });
                let keys = gtk::EventControllerKey::new();
                let pressed = remove.clone();
                keys.connect_key_pressed(move |_, key, _, _| {
                    if matches!(key, gdk::Key::Delete | gdk::Key::BackSpace) {
                        pressed.emit_clicked();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
                remove.add_controller(keys);
                chip.append(&remove);
                chips.insert(&chip, -1);
                if let Some(child) = chip.parent() {
                    child.set_focusable(false);
                }
                removes.push(remove);
            }
            if let Some(i) = refocus.take() {
                match removes.get(i).or(removes.last()) {
                    Some(next) => next.grab_focus(),
                    None => add_to.grab_focus(),
                };
            }
        });
        [row.upcast(), entry.upcast()]
    }
}

/// Scrolling the page must not change a value that passes under the pointer.
pub(super) fn ignore_wheel(widget: &gtk::Widget) {
    let controllers = widget.observe_controllers();
    for i in 0..controllers.n_items() {
        if let Some(scroll) = controllers
            .item(i)
            .and_downcast::<gtk::EventControllerScroll>()
        {
            scroll.set_propagation_phase(gtk::PropagationPhase::None);
        }
    }
    let mut child = widget.first_child();
    while let Some(inner) = child {
        ignore_wheel(&inner);
        child = inner.next_sibling();
    }
}
