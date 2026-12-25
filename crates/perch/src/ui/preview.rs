//! A drawing of the top bar from the current settings and numbers.
use crate::settings::{Level, Segment};
use gtk::gio;
use gtk::prelude::*;
use perch_proto::{BarKind, ItemStyle, Position};

fn level_class(level: Level) -> Option<&'static str> {
    match level {
        Level::Unknown | Level::Normal => None,
        Level::Amber => Some("amber"),
        Level::Red => Some("red"),
    }
}

fn text(content: &str, class: Option<&str>) -> gtk::Label {
    let label = gtk::Label::new(Some(content));
    if let Some(class) = class {
        label.add_css_class(class);
    }
    label
}

fn ring(fill: f64, level: Level) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(14)
        .content_height(14)
        .valign(gtk::Align::Center)
        .build();
    area.set_draw_func(move |_, cr, width, height| {
        let (x, y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
        let full = std::f64::consts::TAU;
        cr.set_line_width(2.4);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
        cr.arc(x, y, 5.0, 0.0, full);
        let _ = cr.stroke();
        let (r, g, b) = match level {
            Level::Unknown => (0.55, 0.55, 0.55),
            Level::Normal => (0.36, 0.78, 0.69),
            Level::Amber => (0.90, 0.65, 0.04),
            Level::Red => (1.0, 0.48, 0.39),
        };
        cr.set_source_rgb(r, g, b);
        cr.arc(x, y, 5.0, -full / 4.0, -full / 4.0 + full * fill);
        let _ = cr.stroke();
    });
    area
}

/// A stand-in shape: the real history lives in the extension.
fn spark() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(28)
        .content_height(14)
        .valign(gtk::Align::Center)
        .build();
    area.set_draw_func(|_, cr, width, height| {
        let points = [0.7, 0.6, 0.65, 0.3, 0.5, 0.45, 0.6, 0.4];
        let step = f64::from(width) / (points.len() - 1) as f64;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.8);
        cr.set_line_width(1.2);
        for (i, y) in points.into_iter().enumerate() {
            cr.line_to(i as f64 * step, y * f64::from(height));
        }
        let _ = cr.stroke();
    });
    area
}

fn icon(kind: BarKind) -> gtk::Image {
    // The first the icon theme has.
    let names: &[&str] = match kind {
        BarKind::Cpu => &["perch-cpu-symbolic"],
        BarKind::Disk => &["perch-disk-symbolic"],
        BarKind::Temperature => &["perch-temperature-symbolic", "weather-clear-symbolic"],
        BarKind::Battery => &["perch-battery-symbolic", "battery-symbolic"],
        _ => &["perch-memory-symbolic"],
    };
    gtk::Image::from_gicon(&gio::ThemedIcon::from_names(names))
}

fn segment(segment: &Segment) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    match segment {
        Segment::Metric {
            label,
            icon,
            kind,
            style,
            value,
            level,
        } => {
            if *icon {
                row.append(&self::icon(*kind));
            }
            if let Some(label) = label {
                row.append(&text(label, Some("key")));
            }
            let percent = text(&format!("{value:.0}%"), level_class(*level));
            percent.add_css_class("numeric");
            match style {
                ItemStyle::Label => row.append(&percent),
                ItemStyle::RingPercent => {
                    row.append(&ring(value / 100.0, *level));
                    row.append(&percent);
                }
                ItemStyle::Ring => row.append(&ring(value / 100.0, *level)),
                ItemStyle::Bar => {
                    let bar = gtk::ProgressBar::new();
                    bar.add_css_class("membar");
                    bar.set_valign(gtk::Align::Center);
                    bar.set_fraction(value / 100.0);
                    row.append(&bar);
                }
                ItemStyle::Graph => row.append(&spark()),
            }
        }
        Segment::Network {
            down,
            up,
            two_lines,
            arrows,
        } => {
            let orientation = if *two_lines {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            };
            let lines = gtk::Box::new(orientation, if *two_lines { 0 } else { 8 });
            for (arrow, value) in [("↓", down), ("↑", up)] {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                if *arrows {
                    line.append(&text(arrow, None));
                }
                let value = gtk::Label::builder()
                    .label(value.as_str())
                    .xalign(1.0)
                    .width_chars(8)
                    .build();
                value.add_css_class("numeric");
                line.append(&value);
                lines.append(&line);
            }
            if *two_lines {
                lines.add_css_class("net");
            }
            lines.set_valign(gtk::Align::Center);
            row.append(&lines);
        }
        Segment::Ring { fill, level } => row.append(&ring(*fill, *level)),
        Segment::Reading {
            label,
            icon,
            kind,
            text: value,
        } => {
            if *icon {
                row.append(&self::icon(*kind));
            }
            if let Some(label) = label {
                row.append(&text(label, Some("key")));
            }
            let value = text(value, None);
            value.add_css_class("numeric");
            row.append(&value);
        }
    }
    row.upcast()
}

/// The top bar in miniature: a left, a centre and a right part around a clock.
pub struct Preview {
    pub widget: gtk::ScrolledWindow,
    zones: [gtk::Box; 3],
    shown: std::cell::RefCell<Vec<(Position, Segment)>>,
}

impl Preview {
    pub fn new() -> Preview {
        let zone = || gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let zones = [zone(), zone(), zone()];
        let clock = gtk::Label::new(Some("Clock"));
        clock.add_css_class("clock");
        let middle = zone();
        middle.append(&zones[1]);
        middle.append(&clock);
        let bar = gtk::CenterBox::new();
        bar.add_css_class("bar-preview");
        bar.set_start_widget(Some(&zones[0]));
        bar.set_center_widget(Some(&middle));
        bar.set_end_widget(Some(&zones[2]));
        // Everything switched on can be wider than the dialog.
        let widget = gtk::ScrolledWindow::builder()
            .child(&bar)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            // Nothing in it to use: no Tab stop.
            .can_focus(false)
            .build();
        widget.update_property(&[gtk::accessible::Property::Label("Top bar preview")]);
        Preview {
            widget,
            zones,
            shown: Default::default(),
        }
    }

    pub fn update(&self, segments: Vec<(Position, Segment)>) {
        if *self.shown.borrow() == segments {
            return;
        }
        for (zone, position) in
            self.zones
                .iter()
                .zip([Position::Left, Position::Center, Position::Right])
        {
            while let Some(child) = zone.first_child() {
                zone.remove(&child);
            }
            for (_, item) in segments.iter().filter(|(at, _)| *at == position) {
                zone.append(&segment(item));
            }
        }
        self.shown.replace(segments);
    }
}
