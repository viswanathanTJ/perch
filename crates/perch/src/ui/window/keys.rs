//! Keys that are more than an accelerator, and the window that lists them all.
use super::*;

/// The keys that press a button or Stop. Holding one repeats it, which must do nothing.
fn presses(key: gdk::Key) -> bool {
    matches!(
        key,
        gdk::Key::Delete
            | gdk::Key::KP_Delete
            | gdk::Key::Return
            | gdk::Key::KP_Enter
            | gdk::Key::ISO_Enter
            | gdk::Key::space
            | gdk::Key::KP_Space
    )
}

impl Window {
    pub(super) fn watch_keys(self: &Rc<Self>) {
        // Ahead of every widget, so that a repeat never reaches a button.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = self.weak();
        keys.connect_key_pressed(move |_, key, code, modifiers| {
            let Some(this) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if presses(key) {
                let first = this.stop.borrow_mut().key_down(code);
                if !first && !this.typing() {
                    return glib::Propagation::Stop;
                }
            }
            let plain = !modifiers
                .intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
            if key == gdk::Key::slash && plain && !this.typing() && !this.dialog_open() {
                gtk::prelude::WidgetExt::activate_action(&this.window, "win.filter", None).ok();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        let weak = self.weak();
        keys.connect_key_released(move |_, _, code, _| {
            if let Some(this) = weak.upgrade() {
                this.stop.borrow_mut().key_up(code);
            }
        });
        self.window.add_controller(keys);
        let weak = self.weak();
        self.window.connect_is_active_notify(move |window| {
            if let Some(this) = weak.upgrade().filter(|_| !window.is_active()) {
                this.stop.borrow_mut().keys_lost();
            }
        });

        // Tab leaves the sidebar for the header and then the page, where by default it
        // would walk every row and change the page under the user.
        let tab = gtk::EventControllerKey::new();
        tab.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = self.weak();
        tab.connect_key_pressed(move |_, key, _, modifiers| {
            let plain = !modifiers
                .intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK);
            if key != gdk::Key::Tab || !plain {
                return glib::Propagation::Proceed;
            }
            if let Some(this) = weak.upgrade() {
                this.focus_header();
            }
            glib::Propagation::Stop
        });
        self.sidebar.list.add_controller(tab);

        self.window.set_help_overlay(Some(&shortcuts()));
    }

    /// The first button above the page; from there Tab goes on into it.
    fn focus_header(&self) {
        let header = self.title.ancestor(adw::HeaderBar::static_type());
        if !header.is_some_and(|h| h.child_focus(gtk::DirectionType::TabForward)) {
            self.focus_content();
        }
    }

    /// Whether the keyboard is in a field, where keys are text.
    fn typing(&self) -> bool {
        gtk::prelude::GtkWindowExt::focus(&self.window)
            .is_some_and(|w| w.is::<gtk::Text>() || w.is::<gtk::TextView>())
    }

    fn dialog_open(&self) -> bool {
        self.window.visible_dialog().is_some()
    }
}

/// Every key the window takes, by group.
const SHORTCUTS: [(&str, &[(&str, &str)]); 4] = [
    (
        "Pages",
        &[
            (
                "<Control>1...9",
                "Go to a page, in the order of the sidebar",
            ),
            (
                "<Control>0 <Control>minus <Control>equal",
                "The tenth to twelfth pages",
            ),
            ("<Alt>1...9", "The same, with Alt"),
            ("<Control>Tab", "Next page"),
            ("<Control><Shift>Tab", "Previous page"),
            ("F9", "Narrow or widen the sidebar"),
        ],
    ),
    (
        "Lists",
        &[
            ("<Control>k", "Search everything"),
            ("<Control>f slash", "Filter the apps or processes"),
            ("Up Down", "Choose a row"),
            ("Return", "Open or close a row"),
            ("Tab", "Move on to the row’s buttons, then leave the list"),
        ],
    ),
    (
        "Graphs",
        &[
            ("Left Right", "Read a graph’s values, moment by moment"),
            ("Escape", "Put the marker away"),
        ],
    ),
    (
        "General",
        &[
            ("Delete", "Stop the chosen row; press again to confirm"),
            ("F5", "Refresh now"),
            ("<Control>comma", "Preferences"),
            ("<Control>question", "Keyboard shortcuts"),
            ("<Control>q", "Quit"),
        ],
    ),
];

fn shortcuts() -> gtk::ShortcutsWindow {
    let escape = |text: &str| glib::markup_escape_text(text).to_string();
    let groups: String = SHORTCUTS
        .iter()
        .map(|(title, keys)| {
            let rows: String = keys
                .iter()
                .map(|(accelerator, title)| {
                    format!(
                        "<child><object class='GtkShortcutsShortcut'>\
                         <property name='accelerator'>{}</property>\
                         <property name='title'>{}</property></object></child>",
                        escape(accelerator),
                        escape(title)
                    )
                })
                .collect();
            format!(
                "<child><object class='GtkShortcutsGroup'>\
                 <property name='title'>{title}</property>{rows}</object></child>"
            )
        })
        .collect();
    let ui = format!(
        "<interface><object class='GtkShortcutsWindow' id='shortcuts'>\
         <property name='title'>Keyboard shortcuts</property>\
         <property name='modal'>true</property>\
         <child><object class='GtkShortcutsSection'>\
         <property name='section-name'>keys</property>\
         <property name='max-height'>20</property>{groups}</object></child>\
         </object></interface>"
    );
    gtk::Builder::from_string(&ui)
        .object("shortcuts")
        .expect("the XML above names it")
}
