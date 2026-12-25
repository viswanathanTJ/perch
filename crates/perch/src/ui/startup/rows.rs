//! A table made of a header and a list, so that the rows keep the list's keyboard handling.
//! Startup and Installed are both one.
use adw::prelude::*;
use gtk::{gio, pango};

#[derive(Debug, Clone, Copy)]
pub struct Column {
    title: &'static str,
    width: i32,
    /// Takes what is left, and is never narrower than `width`.
    wide: bool,
    align: gtk::Align,
}

impl Column {
    pub const fn new(title: &'static str, width: i32) -> Column {
        Column {
            title,
            width,
            wide: false,
            align: gtk::Align::Start,
        }
    }

    pub const fn wide(title: &'static str, at_least: i32) -> Column {
        Column {
            title,
            width: at_least,
            wide: true,
            align: gtk::Align::Start,
        }
    }

    pub const fn end(title: &'static str, width: i32) -> Column {
        Column {
            title,
            width,
            wide: false,
            align: gtk::Align::End,
        }
    }
}

pub fn name_it(widget: &impl IsA<gtk::Accessible>, name: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(name)]);
}

/// One line that gives way before the window has to scroll sideways.
pub fn text(value: &str) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(value)
        .ellipsize(pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    label.add_css_class("numeric");
    label
}

pub fn dim(value: &str) -> gtk::Label {
    let label = text(value);
    label.add_css_class("glass-dim");
    label.set_tooltip_text(Some(value));
    label
}

/// An icon and a name.
pub fn named(icon: &gio::Icon, name: &str) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let image = gtk::Image::from_gicon(icon);
    image.set_pixel_size(22);
    let label = text(name);
    label.add_css_class("row-name");
    label.set_tooltip_text(Some(name));
    line.append(&image);
    line.append(&label);
    line
}

fn cells(columns: &[Column], children: &[&gtk::Widget]) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    for (column, child) in columns.iter().zip(children) {
        let cell = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        cell.set_size_request(column.width, -1);
        // A child that could grow would widen a fixed column in its own row alone.
        cell.set_hexpand(column.wide);
        child.set_hexpand(column.wide || column.align == gtk::Align::End);
        if let Some(label) = child.downcast_ref::<gtk::Label>() {
            label.set_max_width_chars(1);
            label.set_hexpand(true);
            label.set_xalign(if column.align == gtk::Align::End {
                1.0
            } else {
                0.0
            });
        } else if !column.wide {
            child.set_halign(column.align);
        }
        let name = child.last_child().and_downcast::<gtk::Label>();
        if let Some(label) = name.filter(|l| l.has_css_class("row-name")) {
            // A name beside its icon takes the width; a pill keeps its own.
            label.set_hexpand(true);
            label.set_max_width_chars(1);
            child.set_hexpand(true);
            child.set_halign(gtk::Align::Fill);
        }
        child.set_valign(gtk::Align::Center);
        cell.append(*child);
        line.append(&cell);
    }
    line
}

fn header(columns: &[Column]) -> gtk::Box {
    let labels: Vec<gtk::Label> = columns.iter().map(|c| text(c.title)).collect();
    let children: Vec<&gtk::Widget> = labels.iter().map(|l| l.upcast_ref()).collect();
    let line = cells(columns, &children);
    line.add_css_class("table-head");
    line
}

pub fn row<const N: usize>(columns: &[Column; N], children: [&gtk::Widget; N]) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.set_child(Some(&cells(columns, &children)));
    row
}

pub fn list(name: &str) -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("table-list");
    name_it(&list, name);
    list
}

/// A hidden line for what a row has to warn of.
pub fn warning() -> gtk::Label {
    let label = text("");
    label.add_css_class("row-warning");
    label.set_visible(false);
    label.set_wrap(true);
    label.set_ellipsize(gtk::pango::EllipsizeMode::None);
    label
}

/// Puts `line` under a row's columns, clear of the icon.
pub fn add_below(row: &gtk::ListBoxRow, line: &gtk::Label) {
    let Some(columns) = row.child() else { return };
    let body = gtk::Box::new(gtk::Orientation::Vertical, 2);
    row.set_child(Some(&body));
    body.append(&columns);
    line.set_margin_start(28);
    body.append(line);
}

/// The header over the list, scrolling sideways in a window too narrow for them.
pub fn table(columns: &[Column], list: &gtk::ListBox) -> gtk::ScrolledWindow {
    let table = gtk::Box::new(gtk::Orientation::Vertical, 0);
    table.append(&header(columns));
    table.append(list);
    gtk::ScrolledWindow::builder()
        .child(&table)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build()
}
