//! Keep awake: the one way it is asked for, by Preferences, the Overview button and the
//! search, and whether the screen stays on with it.
use super::*;
use std::path::{Path, PathBuf};

/// The window's own saved state, for what the settings file has no room for.
fn state_file() -> PathBuf {
    let set = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    set.filter(|p| p.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".local/state"))
        .join("perch/window")
}

fn load_screen(file: &Path) -> bool {
    let keys = glib::KeyFile::new();
    let _ = keys.load_from_file(file, glib::KeyFileFlags::NONE);
    keys.boolean("awake", "screen").unwrap_or(true)
}

fn save_screen(file: &Path, on: bool) -> Result<(), glib::Error> {
    if let Some(folder) = file.parent() {
        // A failure shows in the save.
        let _ = std::fs::create_dir_all(folder);
    }
    let keys = glib::KeyFile::new();
    let _ = keys.load_from_file(file, glib::KeyFileFlags::NONE);
    keys.set_boolean("awake", "screen", on);
    keys.save_to_file(file)
}

impl Window {
    /// "Keep the screen on too", as it was last chosen.
    pub(in crate::ui) fn keep_screen(&self) -> bool {
        load_screen(&state_file())
    }

    pub(in crate::ui) fn set_keep_screen(&self, on: bool) {
        if let Err(error) = save_screen(&state_file(), on) {
            eprintln!("perch: cannot save the window's state: {error}");
        }
    }

    /// `choice` is `off`, a number of minutes, or `on` for until it is turned off.
    pub(super) fn set_awake(self: &Rc<Self>, choice: &str) {
        let request = (choice != "off").then(|| AwakeRequest {
            minutes: choice.parse().ok(),
            screen: self.keep_screen(),
        });
        self.request_awake(request);
    }

    pub(in crate::ui) fn request_awake(self: &Rc<Self>, request: Option<AwakeRequest>) {
        let Some(daemon) = self.daemon() else {
            self.toast("The service isn’t running");
            return;
        };
        if let Some(request) = request {
            self.set_keep_screen(request.screen);
        }
        let choice = match request {
            None => "off".to_string(),
            Some(AwakeRequest { minutes, .. }) => {
                minutes.map_or_else(|| "on".to_string(), |m| m.to_string())
            }
        };
        self.set_choice("awake", &choice);
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let result = daemon.set_awake(request).await;
            let Some(this) = weak.upgrade() else { return };
            let preferences = this.preferences.borrow().clone();
            match result {
                // Preferences has its own line for this.
                Ok(()) if preferences.is_some() => {}
                Ok(()) if request.is_some() => this.toast("The computer will stay awake"),
                Ok(()) => this.toast("The computer can sleep again"),
                Err(error) => {
                    this.toast(&match error {
                        Error::Absent => "The service isn’t running".to_string(),
                        Error::Failed(message) => format!("Keep awake: {message}"),
                    });
                    // The controls show what was asked for; go back to what is so.
                    if let Some(preferences) = preferences {
                        preferences.forget_awake();
                    }
                }
            }
            this.refresh();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_choice_is_kept_and_on_until_said_otherwise() {
        let folder = std::env::temp_dir().join(format!("perch-awake-{}", std::process::id()));
        let file = folder.join("perch/window");
        assert!(load_screen(&file));
        save_screen(&file, false).unwrap();
        assert!(!load_screen(&file));
        save_screen(&file, true).unwrap();
        assert!(load_screen(&file));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
