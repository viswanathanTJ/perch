//! Config: loading it, changing it, applying it.
use super::*;

impl Window {
    pub(super) fn load_config(self: &Rc<Self>) {
        let Some(daemon) = self.daemon() else { return };
        let weak = self.weak();
        glib::spawn_future_local(async move {
            if let (Ok(config), Some(this)) = (daemon.config().await, weak.upgrade()) {
                this.remote_config(config);
            }
        });
    }

    pub(super) fn remote_config(self: &Rc<Self>, config: Config) {
        let first = self.config.borrow().current().is_none();
        if self.config.borrow_mut().remote(config) {
            self.config_applied();
        }
        if first && self.starts_at_login() {
            self.keep_autostart(false);
        }
        if self.open_preferences.replace(false) {
            self.show_preferences();
        }
    }

    fn starts_at_login(&self) -> bool {
        self.login_setting() == Some(true)
    }

    /// Start at login, once the daemon has said.
    pub(in crate::ui) fn login_setting(&self) -> Option<bool> {
        let config = self.config.borrow();
        config.current().map(|c| c.start_at_login)
    }

    /// The one way the window changes settings.
    pub(in crate::ui) fn edit_config(self: &Rc<Self>, change: impl FnOnce(&mut Config)) {
        let started_at_login = self.starts_at_login();
        let send = self.config.borrow_mut().edit(change);
        self.config_applied();
        if !started_at_login && self.starts_at_login() {
            self.keep_autostart(true);
        }
        let (Some(mut config), Some(daemon)) = (send, self.daemon()) else {
            return;
        };
        let weak = self.weak();
        glib::spawn_future_local(async move {
            loop {
                let result = daemon.set_config(&config).await;
                let Some(this) = weak.upgrade() else { return };
                if let Err(error) = result {
                    this.toast(&match error {
                        Error::Absent => "Not saved: the service isn’t running".to_string(),
                        Error::Failed(message) => format!("Not saved: {message}"),
                    });
                }
                let next = this.config.borrow_mut().sent();
                match next {
                    Next::Send(newer) => config = *newer,
                    Next::Reload => return this.load_config(),
                }
            }
        });
    }

    pub(super) fn config_applied(self: &Rc<Self>) {
        let Some(config) = self.config.borrow().current().cloned() else {
            return;
        };
        // Before the accent, which is mixed differently on dark.
        theme::set_scheme(config.theme);
        self.accent.set(&config.accent);
        self.glass.apply(config.background, config.glass);
        #[cfg(debug_assertions)]
        self.add_style_probe();
        if config.compact {
            self.window.add_css_class("compact");
        } else {
            self.window.remove_css_class("compact");
        }
        let units = Units {
            rate: config.network.unit,
            decimals: config.network.decimals,
        };
        self.units.set(units);
        let preferences = self.preferences.borrow().clone();
        if let Some(preferences) = preferences {
            preferences.sync(&config);
        }
        if let Some(startup) = self.startup.get() {
            startup.sync_perch();
        }
        if self.updated.get().is_some() {
            self.render();
        }
    }

    /// Lets `extension/tests/hung-portal.sh` read the style the window really has.
    #[cfg(debug_assertions)]
    fn add_style_probe(&self) {
        const NAME: &str = "debug-style";
        if self.window.lookup_action(NAME).is_some() {
            return;
        }
        fn style(manager: &adw::StyleManager) -> glib::Variant {
            let (dark, high) = (manager.is_dark(), manager.is_high_contrast());
            format!("dark={dark} high-contrast={high}").to_variant()
        }
        let manager = adw::StyleManager::default();
        let action = gio::SimpleAction::new_stateful(NAME, None, &style(&manager));
        for property in ["dark", "high-contrast"] {
            let action = action.clone();
            manager.connect_notify_local(Some(property), move |manager, _| {
                action.set_state(&style(manager));
            });
        }
        self.window.add_action(&action);
    }

    /// Preferences on one of its sections, which is how the search opens them.
    /// From Preferences: leaves it for the Overview, with its cards ready to rearrange.
    pub(in crate::ui) fn edit_cards(self: &Rc<Self>) {
        let preferences = self.preferences.borrow().clone();
        if let Some(preferences) = preferences {
            preferences.dialog.close();
        }
        if !self.edit_button.is_active() {
            gio::prelude::ActionGroupExt::activate_action(&self.window, "edit-cards", None);
        }
    }

    pub(in crate::ui) fn show_preferences_at(self: &Rc<Self>, section: &str) {
        self.show_preferences();
        let preferences = self.preferences.borrow().clone();
        if let Some(preferences) = preferences {
            preferences.show_section(section);
        }
    }

    /// The pages this machine has.
    pub(in crate::ui) fn listed_pages(&self) -> Vec<Page> {
        self.sidebar.shown()
    }

    pub(super) fn show_preferences(self: &Rc<Self>) {
        let Some(config) = self.config.borrow().current().cloned() else {
            self.toast("Settings are unavailable until the service is running");
            return;
        };
        if self.preferences.borrow().is_some() {
            return;
        }
        let preferences = Preferences::new(self.weak());
        preferences.sync(&config);
        preferences.update_preview(&config, &self.data.borrow().totals);
        let weak = self.weak();
        preferences.dialog.connect_closed(move |_| {
            if let Some(this) = weak.upgrade() {
                this.preferences.replace(None);
            }
        });
        preferences.dialog.present(Some(&self.window));
        self.preferences.replace(Some(preferences));
    }
}
