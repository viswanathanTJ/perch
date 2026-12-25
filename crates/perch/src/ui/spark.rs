//! A small graph with no axes.
use super::canvas::Canvas;
use crate::model::palette::{self, Ink};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default, Clone, PartialEq)]
struct Shown {
    values: Vec<Option<f32>>,
    ink: Option<Ink>,
    max: f32,
}

#[derive(Clone)]
pub struct Spark {
    pub widget: Canvas,
    shown: Rc<RefCell<Shown>>,
}

impl Spark {
    pub fn new(height: i32) -> Spark {
        let widget = Canvas::new(height, gtk::AccessibleRole::Presentation);
        let shown: Rc<RefCell<Shown>> = Default::default();
        let drawn = shown.clone();
        widget.set_draw(move |cr, width, height| draw(cr, width, height, &drawn.borrow()));
        Spark { widget, shown }
    }

    /// `max` is the top of the scale; nothing above it shows.
    pub fn set(&self, values: &[Option<f32>], ink: Ink, max: f32) {
        let next = Shown {
            values: values.to_vec(),
            ink: Some(ink),
            max,
        };
        if *self.shown.borrow() != next {
            self.shown.replace(next);
            self.widget.redraw();
        }
    }

    /// For a change of theme.
    pub fn redraw(&self) {
        self.widget.redraw();
    }
}

fn draw(cr: &gtk::cairo::Context, width: f64, height: f64, shown: &Shown) {
    let (Some(ink), n) = (shown.ink, shown.values.len()) else {
        return;
    };
    if n < 2 || shown.max <= 0.0 {
        return;
    }
    let dark = adw::StyleManager::default().is_dark();
    let color = palette::series(ink, dark);
    let rgb = |v: u8| f64::from(v) / 255.0;
    let x = |i: usize| width * i as f64 / (n - 1) as f64;
    let y = |v: f32| height - 1.0 - f64::from((v / shown.max).clamp(0.0, 1.0)) * (height - 3.0);
    cr.set_line_width(1.5);
    // One shape for each run of readings, so that a gap stays a gap.
    let mut start = 0;
    while start < n {
        if shown.values[start].is_none() {
            start += 1;
            continue;
        }
        let end = (start..n).find(|&i| shown.values[i].is_none()).unwrap_or(n);
        let trace = |cr: &gtk::cairo::Context| {
            for (i, value) in shown.values[start..end].iter().flatten().enumerate() {
                match i {
                    0 => cr.move_to(x(start), y(*value)),
                    i => cr.line_to(x(start + i), y(*value)),
                }
            }
        };
        cr.set_source_rgba(rgb(color.0), rgb(color.1), rgb(color.2), 1.0);
        trace(cr);
        let _ = cr.stroke();
        cr.set_source_rgba(rgb(color.0), rgb(color.1), rgb(color.2), 0.2);
        trace(cr);
        cr.line_to(x(end - 1), height);
        cr.line_to(x(start), height);
        cr.close_path();
        let _ = cr.fill();
        start = end;
    }
}
