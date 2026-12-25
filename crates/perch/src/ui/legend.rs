//! The key under a graph: each series' colour, name and value now.
use crate::format::Units;
use crate::model::palette::{self, Ink};
use crate::model::series::Chart;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;

pub struct Legend {
    pub widget: gtk::FlowBox,
    shown: RefCell<Vec<String>>,
}

impl Legend {
    pub fn new() -> Legend {
        let widget = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .can_focus(false)
            .max_children_per_line(12)
            .column_spacing(14)
            .row_spacing(2)
            .build();
        widget.add_css_class("glass-legend");
        Legend {
            widget,
            shown: Default::default(),
        }
    }

    /// Nothing for a graph of one line. A stack split by app names the apps without
    /// their values, which move too much to read.
    pub fn set(&self, chart: Option<&Chart>, units: Units, values: bool) {
        let entries: Vec<String> =
            chart
                .filter(|c| c.lines.len() > 1)
                .map_or_else(Vec::new, |chart| {
                    let dark = adw::StyleManager::default().is_dark();
                    let mut lines: Vec<_> = chart.lines.iter().collect();
                    if chart.stacked {
                        lines.reverse();
                    }
                    lines
                        .into_iter()
                        .map(|line| {
                            let last = line.values.iter().rev().find_map(|v| *v);
                            let value = last
                                .filter(|_| values)
                                .map(|v| chart.unit.format(f64::from(v), units));
                            entry(line.ink, &line.name, value, dark)
                        })
                        .collect()
                });
        self.widget.set_visible(!entries.is_empty());
        if *self.shown.borrow() == entries {
            return;
        }
        let mut at = self.widget.first_child();
        for markup in &entries {
            match at {
                Some(child) => {
                    let label = child.first_child().and_downcast::<gtk::Label>();
                    if let Some(label) = label {
                        label.set_markup(markup);
                    }
                    at = child.next_sibling();
                }
                None => {
                    let label = gtk::Label::builder().xalign(0.0).use_markup(true).build();
                    label.set_markup(markup);
                    label.add_css_class("numeric");
                    self.widget.insert(&label, -1);
                }
            }
        }
        while let Some(extra) = self.widget.child_at_index(entries.len() as i32) {
            self.widget.remove(&extra);
        }
        let mut child = self.widget.first_child();
        while let Some(c) = child {
            c.set_focusable(false);
            child = c.next_sibling();
        }
        self.shown.replace(entries);
    }
}

fn entry(ink: Ink, name: &str, value: Option<String>, dark: bool) -> String {
    let color = palette::series(ink, dark);
    let value = value.map_or_else(String::new, |v| {
        format!("  <b>{}</b>", glib::markup_escape_text(&v))
    });
    format!(
        "<span foreground='#{:02x}{:02x}{:02x}'>■</span> {}{value}",
        color.0,
        color.1,
        color.2,
        glib::markup_escape_text(name)
    )
}
