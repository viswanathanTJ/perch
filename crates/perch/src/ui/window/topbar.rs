//! The strip under the header that offers to put Perch in the top bar.
use super::*;
use crate::topbar::{self, TopBar};

impl Window {
    pub(super) fn watch_top_bar(self: &Rc<Self>) {
        let weak = self.weak();
        self.banner.connect_button_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.top_bar_pressed();
            }
        });
        // Also on every return to the window, as it may have been switched elsewhere.
        let weak = self.weak();
        self.window.connect_is_active_notify(move |window| {
            if let Some(this) = weak.upgrade().filter(|_| window.is_active()) {
                this.look_at_top_bar();
            }
        });
        #[cfg(debug_assertions)]
        self.add_top_bar_probe();
        self.look_at_top_bar();
    }

    /// `debug-top-bar` holds the last thing seen; activating it presses the button.
    #[cfg(debug_assertions)]
    fn add_top_bar_probe(self: &Rc<Self>) {
        let seen = format!("{:?}", self.top_bar.get()).to_variant();
        let action = gio::SimpleAction::new_stateful("debug-top-bar", None, &seen);
        let weak = self.weak();
        action.connect_activate(move |_, _| {
            if let Some(this) = weak.upgrade() {
                this.top_bar_pressed();
            }
        });
        self.window.add_action(&action);
    }

    /// Start at login means the icon is there after the next login.
    pub(super) fn keep_autostart(self: &Rc<Self>, asked: bool) {
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let changed = topbar::keep_autostart(asked).await;
            let Some(this) = weak.upgrade() else { return };
            match changed {
                Ok(true) => this.look_at_top_bar_soon().await,
                Ok(false) => {}
                Err(error) => this.toast(&error.message),
            }
        });
    }

    /// GNOME loads the extension a moment after the setting changes.
    async fn look_at_top_bar_soon(self: &Rc<Self>) {
        glib::timeout_future(std::time::Duration::from_millis(600)).await;
        self.look_at_top_bar();
    }

    fn look_at_top_bar(self: &Rc<Self>) {
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let state = topbar::look().await;
            let Some(this) = weak.upgrade() else { return };
            this.top_bar.set(state);
            let notice = state.notice();
            if let Some(notice) = &notice {
                this.banner.set_title(notice.text);
                this.banner.set_button_label(notice.button);
            }
            this.banner.set_revealed(notice.is_some());
            #[cfg(debug_assertions)]
            if let Some(probe) = this.window.lookup_action("debug-top-bar") {
                if let Ok(probe) = probe.downcast::<gio::SimpleAction>() {
                    probe.set_state(&format!("{state:?}").to_variant());
                }
            }
        });
    }

    fn top_bar_pressed(self: &Rc<Self>) {
        let weak = self.weak();
        let state = self.top_bar.get();
        glib::spawn_future_local(async move {
            let done = match state {
                TopBar::Outdated | TopBar::NeedsLogin { enabled: true } => {
                    topbar::log_out().await.map_err(|e| e.message().to_string())
                }
                _ => topbar::turn_on(state == TopBar::ExtensionsOff)
                    .await
                    .map_err(|e| e.message.to_string()),
            };
            let Some(this) = weak.upgrade() else { return };
            if let Err(message) = done {
                this.toast(&message);
            }
            this.look_at_top_bar_soon().await;
        });
    }
}
