//! Every `Config` field, applied as soon as it changes, and Keep awake.
use super::preview::Preview;
use super::window::Window;
#[cfg(test)]
mod contrast;
mod form;
mod items;
mod pages;

use crate::settings as logic;
use adw::prelude::*;
use form::{segments, Form};
use perch_proto::*;
use std::rc::{Rc, Weak};

pub struct Preferences {
    pub dialog: adw::Dialog,
    form: Form,
    preview: Preview,
    awake: pages::KeepAwake,
    sections: Vec<(&'static str, gtk::ToggleButton)>,
}

impl Preferences {
    pub fn new(window: Weak<Window>) -> Rc<Preferences> {
        let form = Form {
            window,
            syncing: Default::default(),
            syncs: Default::default(),
        };
        let preview = Preview::new();
        let (awake_page, awake) = pages::keep_awake(&form);

        let stack = gtk::Stack::new();
        // The short ones share a section, so the dialog keeps one size and is not mostly
        // empty.
        let general = pages::general(&[pages::appearance(&form), awake_page, pages::advanced()]);
        let sections: [(&str, gtk::Widget); 3] = [
            ("Top bar", pages::top_bar(&form, &preview).upcast()),
            ("General", general.upcast()),
            ("Rules", pages::rules(&form).upcast()),
        ];
        let names = sections.each_ref().map(|(name, _)| *name);
        for (name, page) in sections {
            // Only a small window scrolls, either way.
            let scroller = gtk::ScrolledWindow::builder().child(&page).build();
            stack.add_named(&scroller, Some(name));
        }

        let (tabs, buttons) = segments("Section", &names);
        tabs.set_halign(gtk::Align::Center);
        tabs.set_margin_bottom(6);
        for (button, name) in buttons.iter().zip(names) {
            let stack = stack.clone();
            button.connect_toggled(move |b| {
                if b.is_active() {
                    stack.set_visible_child_name(name);
                }
            });
        }
        buttons[0].set_active(true);

        let view = adw::ToolbarView::new();
        view.add_css_class("perch-sheet");
        view.add_top_bar(&adw::HeaderBar::new());
        view.add_top_bar(&tabs);
        view.set_content(Some(&stack));
        let dialog = adw::Dialog::builder()
            .title("Preferences")
            .content_width(900)
            .content_height(800)
            .child(&view)
            .build();
        dialog.add_css_class("prefs");
        dialog.set_focus(Some(&buttons[0]));
        Rc::new(Preferences {
            dialog,
            form,
            preview,
            awake,
            sections: names.into_iter().zip(buttons).collect(),
        })
    }

    /// Goes to a section by its tab's name.
    pub fn show_section(&self, section: &str) {
        if let Some((_, tab)) = self.sections.iter().find(|(name, _)| *name == section) {
            tab.set_active(true);
            tab.grab_focus();
        }
    }

    /// Shows `config` without writing it back.
    pub fn sync(&self, config: &Config) {
        self.form.syncing.set(true);
        for sync in self.form.syncs.borrow().iter() {
            sync(config);
        }
        self.form.syncing.set(false);
    }

    pub fn forget_awake(&self) {
        self.awake.forget();
    }

    pub fn update_preview(&self, config: &Config, totals: &Totals) {
        self.preview.update(logic::preview(config, totals));
        let now = glib_now();
        self.form.syncing.set(true);
        self.awake.show(totals.awake, now);
        self.form.syncing.set(false);
    }
}

/// Unix seconds.
fn glib_now() -> u64 {
    (gtk::glib::real_time() / 1_000_000).max(0) as u64
}
