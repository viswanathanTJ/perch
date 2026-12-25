//! A resource page's lower cards, drawn from `model::panels`.
use super::card::Card;
use crate::model::palette::Ink;
use crate::model::panels::{Meter, Panel};
use gtk::prelude::*;
use perch_proto::HealthGrade;
use std::cell::RefCell;

struct MeterView {
    widget: gtk::Box,
    value: gtk::Label,
    bar: gtk::ProgressBar,
    note: gtk::Label,
}

/// The meters and facts a card was built for.
type Shape = (Vec<(String, Ink)>, Vec<String>, bool);

pub struct PanelView {
    pub card: Card,
    aside: gtk::Label,
    quality: gtk::Box,
    meters: gtk::Grid,
    facts: gtk::Grid,
    /// What the widgets below were built for.
    shape: RefCell<Shape>,
    meter_views: RefCell<Vec<MeterView>>,
    fact_values: RefCell<Vec<gtk::Label>>,
}

fn dim(text: &str) -> gtk::Label {
    let label = gtk::Label::builder().label(text).xalign(0.0).build();
    label.add_css_class("glass-dim");
    label
}

/// The class that colours a meter's bar.
fn ink_class(ink: Ink) -> String {
    match ink {
        Ink::Cpu => "cpu".to_string(),
        Ink::Memory => "memory".to_string(),
        Ink::Cache => "cache".to_string(),
        Ink::Gpu => "gpu".to_string(),
        Ink::Disk | Ink::Write => "disk".to_string(),
        Ink::Network | Ink::Upload => "network".to_string(),
        Ink::Battery => "battery".to_string(),
        Ink::App(n) => format!("app{n}"),
        Ink::Rest => "rest".to_string(),
    }
}

impl PanelView {
    pub fn new() -> PanelView {
        let card = Card::new("");
        let aside = dim("");
        card.tools.append(&aside);
        let quality = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        quality.set_homogeneous(true);
        for grade in ["Good", "Fair", "Poor"] {
            let part = gtk::Label::builder().label(grade).xalign(0.0).build();
            part.add_css_class("glass-grade");
            quality.append(&part);
        }
        let meters = gtk::Grid::builder()
            .column_spacing(26)
            .row_spacing(10)
            .column_homogeneous(true)
            .build();
        let facts = gtk::Grid::builder()
            .column_spacing(28)
            .column_homogeneous(true)
            .build();
        card.append(&quality);
        card.append(&meters);
        card.append(&facts);
        PanelView {
            card,
            aside,
            quality,
            meters,
            facts,
            shape: Default::default(),
            meter_views: Default::default(),
            fact_values: Default::default(),
        }
    }

    pub fn set(&self, panel: &Panel) {
        if self.card.title.text() != panel.title {
            self.card.title.set_text(panel.title);
            self.card
                .widget
                .update_property(&[gtk::accessible::Property::Label(panel.title)]);
        }
        self.card.set_sub(&panel.sub);
        self.aside.set_text(&panel.aside);
        self.quality.set_visible(panel.quality.is_some());
        let marked = panel.quality.map(|g| match g {
            HealthGrade::Good | HealthGrade::Unknown => 0,
            HealthGrade::Fair => 1,
            HealthGrade::Poor => 2,
        });
        let mut part = self.quality.first_child();
        let mut i = 0;
        while let Some(label) = part {
            if marked == Some(i) {
                label.add_css_class("on");
            } else {
                label.remove_css_class("on");
            }
            part = label.next_sibling();
            i += 1;
        }
        let shape: Shape = (
            panel
                .meters
                .iter()
                .map(|m| (m.label.clone(), m.ink))
                .collect(),
            panel.facts.iter().map(|f| f.0.clone()).collect(),
            panel.wide,
        );
        if *self.shape.borrow() != shape {
            self.rebuild(panel);
            self.shape.replace(shape);
        }
        for (view, meter) in self.meter_views.borrow().iter().zip(&panel.meters) {
            set_meter(view, meter);
        }
        for (label, (name, value)) in self.fact_values.borrow().iter().zip(&panel.facts) {
            if label.text() != *value {
                label.set_text(value);
                label.set_tooltip_text(Some(&format!("{name}: {value}")));
            }
        }
    }

    fn rebuild(&self, panel: &Panel) {
        for grid in [&self.meters, &self.facts] {
            while let Some(child) = grid.first_child() {
                grid.remove(&child);
            }
        }
        let across = if panel.wide { 4 } else { 1 };
        let views: Vec<MeterView> = panel.meters.iter().map(meter_view).collect();
        for (i, view) in views.iter().enumerate() {
            let i = i as i32;
            self.meters
                .attach(&view.widget, i % across, i / across, 1, 1);
        }
        self.meters.set_visible(!views.is_empty());
        self.meter_views.replace(views);
        let mut values = Vec::new();
        for (i, (name, _)) in panel.facts.iter().enumerate() {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            line.add_css_class("glass-fact");
            let value = gtk::Label::builder()
                .xalign(1.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .build();
            value.add_css_class("numeric");
            line.append(&dim(name));
            line.append(&value);
            let i = i as i32;
            self.facts.attach(&line, i % 2, i / 2, 1, 1);
            values.push(value);
        }
        self.facts.set_visible(!values.is_empty());
        self.fact_values.replace(values);
    }
}

fn meter_view(meter: &Meter) -> MeterView {
    let widget = gtk::Box::new(gtk::Orientation::Vertical, 5);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let label = gtk::Label::builder()
        .label(&meter.label)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let value = gtk::Label::new(None);
    value.add_css_class("strong");
    value.add_css_class("numeric");
    line.append(&label);
    line.append(&value);
    let bar = gtk::ProgressBar::new();
    bar.add_css_class("glass-meter");
    bar.add_css_class(&ink_class(meter.ink));
    bar.update_property(&[gtk::accessible::Property::Label(&meter.label)]);
    let note = dim("");
    note.add_css_class("caption");
    widget.append(&line);
    widget.append(&bar);
    widget.append(&note);
    MeterView {
        widget,
        value,
        bar,
        note,
    }
}

fn set_meter(view: &MeterView, meter: &Meter) {
    if view.value.text() != meter.value {
        view.value.set_text(&meter.value);
    }
    view.bar.set_fraction(meter.fraction);
    let note = meter.note.as_deref().unwrap_or_default();
    view.note.set_text(note);
    view.note.set_visible(!note.is_empty());
}
