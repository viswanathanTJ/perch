//! An app's first letter on its own colour, as every list and graph shows it.
use super::text::Text;
use crate::model::palette::{app_ink, Ink};
use gtk::prelude::*;

pub struct Tile {
    pub widget: Text,
}

impl Tile {
    pub fn new() -> Tile {
        let widget = Text::new(0);
        widget.centre();
        widget.add_css_class("glass-tile");
        widget.set_valign(gtk::Align::Center);
        widget.set_accessible_role(gtk::AccessibleRole::Presentation);
        Tile { widget }
    }

    pub fn set(&self, name: &str) {
        let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        self.widget.set(&letter);
        // Rows are reused, so the letter may be the same while the app is not.
        let Ink::App(colour) = app_ink(name) else {
            return;
        };
        let class = format!("app{colour}");
        if self.widget.has_css_class(&class) {
            return;
        }
        for n in 1..=7 {
            self.widget.remove_css_class(&format!("app{n}"));
        }
        self.widget.add_css_class(&class);
    }
}
