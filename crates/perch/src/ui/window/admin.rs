//! `perch-admin`, started through polkit when the user presses Unlock: what only root may
//! read, to be shown and never acted on. It ends when this window's process does.
use super::*;
use crate::model::admin::overlay;

const HELPER: &str = "/usr/libexec/perch-admin";
const ACTION: &str = "unlock-admin";

pub(super) struct Helper {
    process: gio::Subprocess,
    input: gio::OutputStream,
    output: gio::DataInputStream,
    /// A reading has been asked for and has not come yet.
    waiting: Cell<bool>,
    answered: Cell<bool>,
}

/// What to start, or why it cannot be.
fn command() -> Result<Vec<std::ffi::OsString>, &'static str> {
    // The tests put a stand-in here, so that they never ask for a password.
    #[cfg(debug_assertions)]
    if let Some(stand_in) = std::env::var_os("PERCH_ADMIN_STAND_IN") {
        return Ok(vec![stand_in]);
    }
    if !std::path::Path::new(HELPER).exists() {
        return Err("The administrator helper is not installed");
    }
    Ok(vec!["pkexec".into(), HELPER.into()])
}

impl Helper {
    fn start() -> Result<Helper, String> {
        let command = command()?;
        let command: Vec<&std::ffi::OsStr> = command.iter().map(AsRef::as_ref).collect();
        let flags = gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDOUT_PIPE;
        let process = gio::Subprocess::newv(&command, flags).map_err(|e| e.to_string())?;
        let (Some(input), Some(output)) = (process.stdin_pipe(), process.stdout_pipe()) else {
            return Err("no pipes to the helper".to_string());
        };
        Ok(Helper {
            process,
            input,
            output: gio::DataInputStream::new(&output),
            waiting: Cell::new(false),
            answered: Cell::new(false),
        })
    }

    /// One line asks, one line answers. `None` once the helper has gone or talks nonsense.
    async fn read(&self) -> Option<AdminReading> {
        let priority = glib::Priority::DEFAULT;
        let asked = self.input.write_all_future(b"\n".to_vec(), priority);
        // A refused helper is already gone: what matters is how it ended.
        let _ = asked.await;
        let line = self.output.read_line_utf8_future(priority).await.ok()??;
        serde_json::from_str(&line).ok()
    }
}

impl Window {
    pub(super) fn add_admin_action(self: &Rc<Self>) {
        self.add_action(ACTION, |w| w.unlock_admin());
    }

    fn allow_unlock(&self, allowed: bool) {
        let action = self.window.lookup_action(ACTION);
        if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
            action.set_enabled(allowed);
        }
    }

    fn unlock_admin(self: &Rc<Self>) {
        if self.admin.borrow().is_some() {
            return;
        }
        match Helper::start() {
            Ok(helper) => {
                self.admin.replace(Some(Rc::new(helper)));
                self.allow_unlock(false);
                self.ask_admin();
            }
            Err(why) => self.toast(&format!("Not unlocked: {why}")),
        }
    }

    /// One reading at a time; a helper still waiting for the password is left to wait.
    pub(super) fn ask_admin(self: &Rc<Self>) {
        let Some(helper) = self.admin.borrow().clone() else {
            return;
        };
        if helper.waiting.replace(true) {
            return;
        }
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let reading = helper.read().await;
            helper.waiting.set(false);
            let Some(this) = weak.upgrade() else { return };
            let Some(reading) = reading else {
                this.lock_admin(&helper).await;
                return;
            };
            overlay(&mut this.data.borrow_mut().apps, &reading);
            this.admin_reading.replace(Some(reading));
            if !helper.answered.replace(true) {
                this.toast("Unlocked: drive health, processor watts and system processes");
                this.render();
            }
        });
    }

    /// Back to what the service alone can tell, with Unlock offered again.
    async fn lock_admin(self: &Rc<Self>, helper: &Helper) {
        let _ = helper.input.close(gio::Cancellable::NONE);
        let _ = helper.process.wait_future().await;
        self.admin.replace(None);
        self.admin_reading.replace(None);
        self.allow_unlock(true);
        // What `pkexec` answers when the password box is closed or the password refused.
        let refused =
            helper.process.has_exited() && [126, 127].contains(&helper.process.exit_status());
        self.toast(if refused && !helper.answered.get() {
            "Not unlocked: administrator access was not given"
        } else {
            "The administrator helper stopped"
        });
        self.render();
    }
}
