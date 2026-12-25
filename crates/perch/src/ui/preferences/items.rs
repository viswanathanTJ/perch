//! The Top bar section's table: each item's parts, where it sits and in what order.
use super::form::{name_it, segments, Form};
use crate::settings as logic;
use adw::prelude::*;
use gtk::{gdk, glib};
use perch_proto::*;

/// Column widths: item, show, icon, name, style, position, order.
const WIDTHS: [i32; 7] = [180, 52, 52, 52, 128, 208, 68];
const HEADS: [&str; 7] = ["Item", "Show", "Icon", "Name", "Style", "Position", "Order"];
const POSITIONS: [(Position, &str); 3] = [
    (Position::Left, "Left"),
    (Position::Center, "Centre"),
    (Position::Right, "Right"),
];

struct ItemRow {
    kind: BarKind,
    row: gtk::Box,
    up: gtk::Button,
    down: gtk::Button,
}

fn cell(column: usize, child: Option<&gtk::Widget>) -> gtk::Box {
    let cell = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    cell.set_size_request(WIDTHS[column], -1);
    if let Some(child) = child {
        child.set_halign(gtk::Align::Start);
        child.set_valign(gtk::Align::Center);
        cell.append(child);
    }
    cell
}

fn line() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, 8)
}

fn item(config: &Config, kind: BarKind) -> Option<&BarItem> {
    config.bar.items.iter().find(|i| i.kind == kind)
}

/// Moves `kind` to where `target` is.
fn drop_kind(form: &Form, kind: BarKind, target: BarKind) {
    form.edit(|c| {
        let at = |kind| c.bar.items.iter().position(|i| i.kind == kind);
        if let (Some(from), Some(to)) = (at(kind), at(target)) {
            logic::move_item(&mut c.bar.items, from, to);
        }
    });
}

/// A handle to drag the row by, and the row as a place to drop another.
fn drag_and_drop(form: &Form, kind: BarKind, row: &gtk::Box) -> gtk::Image {
    let handle = gtk::Image::from_icon_name("list-drag-handle-symbolic");
    handle.set_tooltip_text(Some("Drag to reorder, or press Alt+Up / Alt+Down"));
    let drag = gtk::DragSource::builder()
        .actions(gdk::DragAction::MOVE)
        .build();
    let code = kind as u32;
    drag.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&code.to_value())));
    handle.add_controller(drag);

    let drop = gtk::DropTarget::new(glib::Type::U32, gdk::DragAction::MOVE);
    let form = form.clone();
    drop.connect_drop(move |_, value, _, _| {
        let dragged = value.get::<u32>().ok().and_then(|code| {
            let items = Config::default().bar.items;
            items.into_iter().find(|i| i.kind as u32 == code)
        });
        let Some(dragged) = dragged else { return false };
        let form = form.clone();
        // The rows are reordered by this, so let the drop finish first.
        glib::idle_add_local_once(move || drop_kind(&form, dragged.kind, kind));
        true
    });
    row.add_controller(drop);
    handle
}

/// `sanitized` lists every kind, so this only ever finds one.
fn edit_item(form: &Form, kind: BarKind, change: impl FnOnce(&mut BarItem)) {
    form.edit(|c| {
        if let Some(item) = c.bar.items.iter_mut().find(|i| i.kind == kind) {
            change(item);
        }
    });
}

fn move_kind(form: &Form, kind: BarKind, step: isize) {
    let form = form.clone();
    // The rows are reordered by this edit, so let the current event finish first.
    glib::idle_add_local_once(move || {
        form.edit(|c| {
            let from = c.bar.items.iter().position(|i| i.kind == kind);
            if let Some((from, to)) = from.and_then(|f| Some((f, f.checked_add_signed(step)?))) {
                logic::move_item(&mut c.bar.items, from, to);
            }
        });
    });
}

fn part_switch(
    form: &Form,
    kind: BarKind,
    what: &str,
    get: fn(&BarItem) -> bool,
    set: fn(&mut BarItem, bool),
) -> gtk::Switch {
    let switch = gtk::Switch::new();
    name_it(&switch, what);
    let chosen = form.clone();
    switch.connect_active_notify(move |s| edit_item(&chosen, kind, |i| set(i, s.is_active())));
    let shown = switch.clone();
    form.on_sync(move |c| shown.set_active(item(c, kind).is_some_and(get)));
    switch
}

fn style_choice(form: &Form, kind: BarKind, title: &str) -> gtk::DropDown {
    let labels: Vec<&str> = logic::ITEM_STYLES.iter().map(|(_, l)| *l).collect();
    let styles = gtk::DropDown::from_strings(&labels);
    name_it(&styles, &format!("{title} style"));
    super::form::ignore_wheel(styles.upcast_ref());
    let chosen = form.clone();
    styles.connect_selected_notify(move |d| {
        if let Some(&(style, _)) = logic::ITEM_STYLES.get(d.selected() as usize) {
            edit_item(&chosen, kind, |i| i.style = style);
        }
    });
    let shown = styles.clone();
    form.on_sync(move |c| {
        let style = item(c, kind).map(|i| i.style).unwrap_or_default();
        let at = logic::ITEM_STYLES.iter().position(|(s, _)| *s == style);
        shown.set_selected(at.unwrap_or(0) as u32);
    });
    styles
}

fn position_choice(form: &Form, kind: BarKind, title: &str) -> gtk::Box {
    let labels: Vec<&str> = POSITIONS.iter().map(|(_, l)| *l).collect();
    let (group, buttons) = segments(&format!("{title} position"), &labels);
    for (button, (position, _)) in buttons.iter().zip(POSITIONS) {
        let chosen = form.clone();
        button.connect_toggled(move |b| {
            if b.is_active() {
                edit_item(&chosen, kind, |i| i.position = position);
            }
        });
    }
    form.on_sync(move |c| {
        let at = item(c, kind).map(|i| i.position);
        for (button, (position, _)) in buttons.iter().zip(POSITIONS) {
            button.set_active(at == Some(position));
        }
    });
    group
}

fn item_row(form: &Form, kind: BarKind) -> ItemRow {
    use BarKind::*;
    let title = logic::item_title(kind);
    let row = line();
    row.add_css_class("bar-item");

    let name = line();
    name.append(&drag_and_drop(form, kind, &row));
    name.append(&gtk::Label::new(Some(title)));
    row.append(&cell(0, Some(name.upcast_ref())));
    let show = part_switch(
        form,
        kind,
        &format!("Show {title}"),
        |i| i.shown,
        |i, v| i.shown = v,
    );
    row.append(&cell(1, Some(show.upcast_ref())));
    let icon = (kind != Ring).then(|| {
        let what = if kind == Network {
            format!("{title} arrows")
        } else {
            format!("{title} icon")
        };
        part_switch(form, kind, &what, |i| i.icon, |i, v| i.icon = v)
    });
    row.append(&cell(2, icon.as_ref().map(|w| w.upcast_ref())));
    let word = (!matches!(kind, Ring | Network)).then(|| {
        part_switch(
            form,
            kind,
            &format!("{title} name"),
            |i| i.name,
            |i, v| i.name = v,
        )
    });
    row.append(&cell(3, word.as_ref().map(|w| w.upcast_ref())));
    let style = logic::has_style(kind).then(|| style_choice(form, kind, title));
    row.append(&cell(4, style.as_ref().map(|w| w.upcast_ref())));
    let position = position_choice(form, kind, title);
    row.append(&cell(5, Some(position.upcast_ref())));

    let order = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    let button = |icon: &str, word: &str, step: isize| {
        let button = gtk::Button::from_icon_name(icon);
        button.add_css_class("flat");
        button.set_tooltip_text(Some("Alt+Up and Alt+Down move the focused row"));
        name_it(&button, &format!("Move {title} {word}"));
        let form = form.clone();
        button.connect_clicked(move |_| move_kind(&form, kind, step));
        order.append(&button);
        button
    };
    let up = button("go-up-symbolic", "earlier", -1);
    let down = button("go-down-symbolic", "later", 1);
    row.append(&cell(6, Some(order.upcast_ref())));

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let keyed = form.clone();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        let step = match key {
            gdk::Key::Up => -1,
            gdk::Key::Down => 1,
            _ => return glib::Propagation::Proceed,
        };
        if !modifiers.contains(gdk::ModifierType::ALT_MASK) {
            return glib::Propagation::Proceed;
        }
        move_kind(&keyed, kind, step);
        glib::Propagation::Stop
    });
    row.add_controller(keys);

    ItemRow {
        kind,
        row,
        up,
        down,
    }
}

/// The header and one row per item, kept in the configured order.
pub(super) fn item_table(form: &Form) -> gtk::Box {
    let table = gtk::Box::new(gtk::Orientation::Vertical, 0);
    table.add_css_class("bar-items");
    let head = line();
    head.add_css_class("bar-head");
    for (i, text) in HEADS.into_iter().enumerate() {
        let label = gtk::Label::new(Some(text));
        label.add_css_class("dim-label");
        head.append(&cell(i, Some(label.upcast_ref())));
    }
    table.append(&head);
    let rows: Vec<ItemRow> = Config::default()
        .bar
        .items
        .iter()
        .map(|i| item_row(form, i.kind))
        .collect();
    for row in &rows {
        table.append(&row.row);
    }
    let sorted = table.clone();
    form.on_sync(move |c| {
        let focus = rows
            .iter()
            .flat_map(|r| [&r.up, &r.down])
            .find(|b| b.has_focus());
        let order: Vec<&ItemRow> = c
            .bar
            .items
            .iter()
            .filter_map(|i| rows.iter().find(|r| r.kind == i.kind))
            .collect();
        let mut before = head.clone();
        for (i, item) in order.iter().enumerate() {
            // Moving a child keeps the focus in it, where removing it would not.
            if item.row.prev_sibling().as_ref() != Some(before.upcast_ref()) {
                sorted.reorder_child_after(&item.row, Some(&before));
            }
            item.up.set_sensitive(i > 0);
            item.down.set_sensitive(i + 1 < order.len());
            before = item.row.clone();
        }
        // A button that reached an end hands the focus to its neighbour.
        if let Some(focused) = focus.filter(|b| !b.is_sensitive()) {
            for r in &rows {
                if &r.up == focused {
                    r.down.grab_focus();
                } else if &r.down == focused {
                    r.up.grab_focus();
                }
            }
        }
    });
    table
}
