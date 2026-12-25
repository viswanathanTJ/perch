//! The glass sheets every page is made of.
use gtk::prelude::*;

/// A title, one plain sentence, the card's own controls, and then its content.
pub struct Card {
    pub widget: gtk::Box,
    /// Holds the title; a page may put a button there instead.
    pub heading: gtk::Box,
    pub title: gtk::Label,
    /// At the right end of the title's line.
    pub tools: gtk::Box,
    pub sub: gtk::Label,
}

impl Card {
    pub fn new(title: &str) -> Card {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 6);
        widget.add_css_class("glass-card");
        widget.set_accessible_role(gtk::AccessibleRole::Group);
        widget.update_property(&[gtk::accessible::Property::Label(title)]);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        heading.set_hexpand(true);
        let name = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        name.add_css_class("glass-title");
        heading.append(&name);
        let tools = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.append(&heading);
        line.append(&tools);
        let sub = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .visible(false)
            .build();
        sub.add_css_class("glass-dim");
        widget.append(&line);
        widget.append(&sub);
        Card {
            widget,
            heading,
            title: name,
            tools,
            sub,
        }
    }

    pub fn append(&self, child: &impl IsA<gtk::Widget>) {
        self.widget.append(child);
    }

    /// An empty sentence takes no room.
    pub fn set_sub(&self, text: &str) {
        if self.sub.text() != text {
            self.sub.set_text(text);
        }
        self.sub.set_visible(!text.is_empty());
    }
}

/// A row of choices, of which the string action `action` marks one.
pub fn segmented(action: &str, choices: &[(&str, &str)], label: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    row.add_css_class("glass-seg");
    row.set_valign(gtk::Align::Center);
    row.set_accessible_role(gtk::AccessibleRole::Group);
    row.update_property(&[gtk::accessible::Property::Label(label)]);
    for (target, text) in choices {
        let button = gtk::ToggleButton::with_label(text);
        button.set_action_target_value(Some(&target.to_variant()));
        button.set_action_name(Some(action));
        row.append(&button);
    }
    row
}
