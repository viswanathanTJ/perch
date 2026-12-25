//! A graph over time with a scale, clock times and a read-out, by pointer or arrow keys.
//! One marker is shared by every graph of a page.
use super::canvas::Canvas;
use crate::format::Units;
use crate::model::palette::{self, Ink, Rgb};
use crate::model::series::{self, Chart};
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk, pango};
use perch_proto::HISTORY_POINTS;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The moment marked on every graph that shares this.
#[derive(Clone, Default)]
pub struct Marker {
    at: Rc<Cell<Option<usize>>>,
    graphs: Rc<RefCell<Vec<glib::WeakRef<Canvas>>>>,
}

impl Marker {
    fn set(&self, at: Option<usize>) {
        if self.at.replace(at) == at {
            return;
        }
        self.graphs.borrow_mut().retain(|g| {
            let graph = g.upgrade();
            if let Some(graph) = &graph {
                graph.queue_draw();
            }
            graph.is_some()
        });
    }
}

#[derive(Default)]
struct Shown {
    chart: Option<Chart>,
    units: Units,
    /// Said when there is nothing to draw.
    empty: String,
    /// Where the plot begins and how wide it is, as last drawn.
    plot: Cell<(f64, f64)>,
}

struct Inner {
    shown: RefCell<Shown>,
    marker: Marker,
    popover: gtk::Popover,
    rows: gtk::Grid,
    title: String,
}

#[derive(Clone)]
pub struct Graph {
    pub widget: Canvas,
    inner: Rc<Inner>,
}

impl Graph {
    pub fn new(marker: &Marker, height: i32, title: &str) -> Graph {
        let widget = Canvas::new(height, gtk::AccessibleRole::Img);
        widget.set_vexpand(true);
        widget.set_focusable(true);
        widget.add_css_class("glass-graph");
        widget.update_property(&[gtk::accessible::Property::Label(title)]);
        let rows = gtk::Grid::builder()
            .column_spacing(8)
            .row_spacing(2)
            .build();
        let popover = gtk::Popover::builder()
            .autohide(false)
            .can_target(false)
            .position(gtk::PositionType::Right)
            .child(&rows)
            .build();
        popover.set_parent(&widget);
        let inner = Rc::new(Inner {
            shown: Default::default(),
            marker: marker.clone(),
            popover: popover.clone(),
            rows,
            title: title.to_string(),
        });
        widget.connect_destroy(move |_| popover.unparent());
        marker.graphs.borrow_mut().push(widget.downgrade());
        let graph = Graph { widget, inner };
        let inner = Rc::downgrade(&graph.inner);
        graph.widget.set_draw(move |cr, _, height| {
            if let Some(inner) = inner.upgrade() {
                draw(cr, height, &inner);
            }
        });
        let inner = Rc::downgrade(&graph.inner);
        let area = graph.widget.downgrade();
        graph.widget.set_under(move |snapshot, width, height| {
            if let (Some(area), Some(inner)) = (area.upgrade(), inner.upgrade()) {
                scale(&area, snapshot, width, height, &inner);
            }
        });
        let inner = Rc::downgrade(&graph.inner);
        graph.widget.set_over(move |snapshot, _, height| {
            if let Some(inner) = inner.upgrade() {
                mark(snapshot, height, &inner);
            }
        });
        graph.watch_pointer();
        graph.watch_keys();
        graph
    }

    /// Redraws only when what is shown has changed.
    pub fn set(&self, chart: Option<Chart>, units: Units, empty: &str) {
        let mut shown = self.inner.shown.borrow_mut();
        if shown.chart == chart && shown.units == units && shown.empty == empty {
            return;
        }
        shown.chart = chart;
        shown.units = units;
        shown.empty = empty.to_string();
        drop(shown);
        self.widget.redraw();
        if self.inner.popover.is_visible() {
            if let Some(at) = self.inner.marker.at.get() {
                fill(&self.inner, at);
            }
        }
    }

    /// The card's sentence, for a screen reader.
    pub fn describe(&self, sentence: &str) {
        let label = format!("{}. {sentence}", self.inner.title);
        self.widget
            .update_property(&[gtk::accessible::Property::Label(label.trim_end())]);
    }

    fn watch_pointer(&self) {
        let motion = gtk::EventControllerMotion::new();
        let inner = Rc::downgrade(&self.inner);
        let area = self.widget.downgrade();
        motion.connect_motion(move |_, x, _| {
            let (Some(inner), Some(area)) = (inner.upgrade(), area.upgrade()) else {
                return;
            };
            let (left, width) = inner.shown.borrow().plot.get();
            let at = ((x - left) / width.max(1.0) * (HISTORY_POINTS - 1) as f64).round();
            if (0.0..HISTORY_POINTS as f64).contains(&at) {
                read(&inner, &area, at as usize);
            } else {
                put_away(&inner);
            }
        });
        let inner = Rc::downgrade(&self.inner);
        motion.connect_leave(move |_| {
            if let Some(inner) = inner.upgrade() {
                put_away(&inner);
            }
        });
        self.widget.add_controller(motion);
    }

    fn watch_keys(&self) {
        let keys = gtk::EventControllerKey::new();
        let inner = Rc::downgrade(&self.inner);
        let area = self.widget.downgrade();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let (Some(inner), Some(area)) = (inner.upgrade(), area.upgrade()) else {
                return glib::Propagation::Proceed;
            };
            let last = HISTORY_POINTS - 1;
            let step = match modifiers.contains(gdk::ModifierType::CONTROL_MASK) {
                true => 12,
                false => 1,
            };
            let now = inner.marker.at.get();
            let next = match key {
                gdk::Key::Left => now.map_or(last, |i| i.saturating_sub(step)),
                gdk::Key::Right => now.map_or(last, |i| (i + step).min(last)),
                gdk::Key::Home => 0,
                gdk::Key::End => last,
                gdk::Key::Escape if now.is_some() => {
                    put_away(&inner);
                    return glib::Propagation::Stop;
                }
                _ => return glib::Propagation::Proceed,
            };
            read(&inner, &area, next);
            glib::Propagation::Stop
        });
        self.widget.add_controller(keys);
        let focus = gtk::EventControllerFocus::new();
        let inner = Rc::downgrade(&self.inner);
        focus.connect_leave(move |_| {
            if let Some(inner) = inner.upgrade() {
                put_away(&inner);
            }
        });
        self.widget.add_controller(focus);
    }
}

fn put_away(inner: &Inner) {
    inner.popover.popdown();
    inner.marker.set(None);
}

/// Marks point `at` and shows what every line read then.
fn read(inner: &Inner, area: &Canvas, at: usize) {
    if inner.shown.borrow().chart.is_none() {
        return;
    }
    inner.marker.set(Some(at));
    let said = fill(inner, at);
    area.update_property(&[gtk::accessible::Property::Description(&said)]);
    let (left, width) = inner.shown.borrow().plot.get();
    let x = left + width * at as f64 / (HISTORY_POINTS - 1) as f64;
    let rect = gdk::Rectangle::new(x as i32, area.height() / 2, 8, 1);
    let flip = x > f64::from(area.width()) * 0.6;
    inner.popover.set_position(match flip {
        true => gtk::PositionType::Left,
        false => gtk::PositionType::Right,
    });
    inner.popover.set_pointing_to(Some(&rect));
    inner.popover.popup();
}

/// Fills the read-out, and returns it as one sentence.
fn fill(inner: &Inner, at: usize) -> String {
    let shown = inner.shown.borrow();
    let Some(chart) = &shown.chart else {
        return String::new();
    };
    while let Some(child) = inner.rows.first_child() {
        inner.rows.remove(&child);
    }
    let time = (chart.time_ms(at) / 1000) as i64 + utc_offset();
    let time = series::clock(time, chart.span_secs <= 300);
    let dark = adw::StyleManager::default().is_dark();
    let head = gtk::Label::builder().label(&time).xalign(0.0).build();
    head.add_css_class("heading");
    inner.rows.attach(&head, 0, 0, 3, 1);
    let mut said = vec![time];
    let mut total = 0.0;
    let mut row = 1;
    // Top of the stack first, as it is drawn.
    let lines: Vec<_> = match chart.stacked {
        true => chart.lines.iter().rev().collect(),
        false => chart.lines.iter().collect(),
    };
    let mut add = |dot: Option<Ink>, name: &str, value: String| {
        if let Some(ink) = dot {
            let color = palette::series(ink, dark);
            let square = gtk::Label::new(None);
            square.set_markup(&format!(
                "<span foreground='#{:02x}{:02x}{:02x}'>■</span>",
                color.0, color.1, color.2
            ));
            inner.rows.attach(&square, 0, row, 1, 1);
        }
        let label = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .max_width_chars(28)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let amount = gtk::Label::builder().label(&value).xalign(1.0).build();
        amount.add_css_class("numeric");
        inner.rows.attach(&label, 1, row, 1, 1);
        inner.rows.attach(&amount, 2, row, 1, 1);
        said.push(format!("{name} {value}"));
        row += 1;
    };
    for line in lines {
        let value = line.values.get(at).copied().flatten().map(f64::from);
        total += value.unwrap_or(0.0);
        let text = value.map_or_else(
            || "not recorded".to_string(),
            |v| chart.unit.format(v, shown.units),
        );
        add(Some(line.ink), &line.name, text);
    }
    if chart.stacked {
        add(None, "Total", chart.unit.format(total, shown.units));
    }
    said.join(", ")
}

/// The local time zone's seconds east of UTC.
pub fn utc_offset() -> i64 {
    glib::DateTime::now_local().map_or(0, |now| now.utc_offset().as_seconds())
}

/// Room above the plot.
const TOP: f64 = 7.0;

/// The plot's height, over the clock times.
fn plot_height(height: f64) -> f64 {
    (height - TOP - 20.0).max(1.0)
}

fn set_color(cr: &gtk::cairo::Context, color: Rgb, alpha: f64) {
    let channel = |v: u8| f64::from(v) / 255.0;
    cr.set_source_rgba(channel(color.0), channel(color.1), channel(color.2), alpha);
}

fn rgba(color: Rgb, alpha: f64) -> gdk::RGBA {
    let channel = |v: u8| f32::from(v) / 255.0;
    gdk::RGBA::new(
        channel(color.0),
        channel(color.1),
        channel(color.2),
        alpha as f32,
    )
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> graphene::Rect {
    graphene::Rect::new(x as f32, y as f32, width as f32, height as f32)
}

/// The levels and clock times, with their words, and where the plot goes between them.
fn scale(area: &Canvas, snapshot: &gtk::Snapshot, width: f64, height: f64, inner: &Inner) {
    let shown = inner.shown.borrow();
    let dark = adw::StyleManager::default().is_dark();
    let scheme = palette::scheme(dark, 0, false);
    let mut font = area.pango_context().font_description().unwrap_or_default();
    font.set_absolute_size(12.0 * f64::from(pango::SCALE));
    font.set_weight(pango::Weight::Normal);
    let text = |words: &str| {
        let layout = area.create_pango_layout(Some(words));
        layout.set_font_description(Some(&font));
        let width = f64::from(layout.size().0) / f64::from(pango::SCALE);
        (layout, width)
    };
    // `y` is the line the letters stand on.
    let write = |layout: &pango::Layout, x: f64, y: f64| {
        let base = f64::from(layout.baseline()) / f64::from(pango::SCALE);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(x as f32, (y - base) as f32));
        snapshot.append_layout(layout, &rgba(scheme.dim, 1.0));
        snapshot.restore();
    };
    let Some(chart) = &shown.chart else {
        let (layout, wide) = text(&shown.empty);
        write(&layout, (width - wide) / 2.0, height / 2.0);
        return;
    };
    let (top_value, mut steps) = chart.scale(shown.units);
    let plot_height = plot_height(height);
    if plot_height < 90.0 {
        steps = if steps % 2 == 0 { 2 } else { 1 };
    }
    let labels: Vec<_> = (0..=steps)
        .map(|i| match i {
            0 => text("0"),
            i => {
                let value = top_value * f64::from(i) / f64::from(steps);
                let words = chart.unit.format(value, shown.units);
                text(&words.replace(".0 ", " ").replace(".0%", "%"))
            }
        })
        .collect();
    let left = labels.iter().map(|l| l.1).fold(0.0, f64::max) + 9.0;
    let plot = (width - left - 4.0).max(1.0);
    shown.plot.set((left, plot));
    for (i, (layout, wide)) in labels.iter().enumerate() {
        let level = (TOP + plot_height * (1.0 - i as f64 / f64::from(steps))).round();
        let line = rgba(scheme.line.0, scheme.line.1);
        snapshot.append_color(&line, &rect(left, level, plot, 1.0));
        write(layout, left - 9.0 - wide, level + 4.5);
    }
    let narrow = width < 330.0;
    for (place, label) in series::ticks(chart.end_ms, chart.span_secs, utc_offset(), narrow) {
        let at = left + place * plot;
        if at > left + 18.0 && at < width - 22.0 {
            let (layout, wide) = text(&label);
            write(&layout, at - wide / 2.0, height - 5.0);
        }
    }
}

/// The lines and what they fill.
fn draw(cr: &gtk::cairo::Context, height: f64, inner: &Inner) {
    let shown = inner.shown.borrow();
    let Some(chart) = &shown.chart else {
        return;
    };
    let dark = adw::StyleManager::default().is_dark();
    let (top_value, _) = chart.scale(shown.units);
    let plot_height = plot_height(height);
    let (left, plot) = shown.plot.get();
    let x = |i: usize| left + plot * i as f64 / (HISTORY_POINTS - 1) as f64;
    let y = |v: f32| TOP + plot_height * (1.0 - (f64::from(v) / top_value).clamp(0.0, 1.0));
    let layers = chart.layers();
    for (line, (lower, upper)) in chart.lines.iter().zip(&layers) {
        let color = palette::series(line.ink, dark);
        let mut start = 0;
        while start < HISTORY_POINTS {
            let has = |i: usize| upper.get(i).copied().flatten().is_some();
            if !has(start) {
                start += 1;
                continue;
            }
            let end = (start..HISTORY_POINTS)
                .find(|&i| !has(i))
                .unwrap_or(HISTORY_POINTS);
            let trace = || {
                for (i, v) in upper[start..end].iter().flatten().enumerate() {
                    match i {
                        0 => cr.move_to(x(start), y(*v)),
                        i => cr.line_to(x(start + i), y(*v)),
                    }
                }
            };
            if !line.bare {
                trace();
                for i in (start..end).rev() {
                    cr.line_to(x(i), y(lower[i].unwrap_or(0.0)));
                }
                cr.close_path();
                set_color(cr, color, if chart.stacked { 0.42 } else { 0.26 });
                let _ = cr.fill();
            }
            trace();
            cr.set_line_width(if line.bare { 2.0 } else { 1.6 });
            set_color(cr, color, 1.0);
            let _ = cr.stroke();
            start = end;
        }
    }
}

/// The line at the marked moment and a dot on each graph line, over the kept picture.
fn mark(snapshot: &gtk::Snapshot, height: f64, inner: &Inner) {
    let shown = inner.shown.borrow();
    let (Some(at), Some(chart)) = (inner.marker.at.get(), &shown.chart) else {
        return;
    };
    let dark = adw::StyleManager::default().is_dark();
    let (left, plot) = shown.plot.get();
    let x = left + plot * at as f64 / (HISTORY_POINTS - 1) as f64;
    let plot_height = plot_height(height);
    let ink = palette::scheme(dark, 0, false).ink;
    snapshot.append_color(&rgba(ink, 0.55), &rect(x.round(), TOP, 1.0, plot_height));
    let (top_value, _) = chart.scale(shown.units);
    for (line, (_, upper)) in chart.lines.iter().zip(&chart.layers()) {
        if let Some(v) = upper.get(at).copied().flatten() {
            let y = TOP + plot_height * (1.0 - (f64::from(v) / top_value).clamp(0.0, 1.0));
            let dot = rect(x - 3.0, y - 3.0, 6.0, 6.0);
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(dot, 3.0));
            snapshot.append_color(&rgba(palette::series(line.ink, dark), 1.0), &dot);
            snapshot.pop();
        }
    }
}
