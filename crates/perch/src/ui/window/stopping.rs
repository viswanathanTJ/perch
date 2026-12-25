//! The Stop flow: arm, send, report refusals.
use super::*;

impl Window {
    /// The first press asks, the second stops; see `stop.rs` for what counts.
    pub(in crate::ui) fn press_stop(self: &Rc<Self>, button: Button) {
        let targets = {
            let data = self.data.borrow();
            match button {
                Button::App(root) => stop::app_targets(&data.apps, root),
                Button::Process(id) => stop::process_targets(&data.apps, id),
            }
        };
        let confirm = self
            .config
            .borrow()
            .current()
            .is_none_or(|c| c.confirm_stop);
        let press = self
            .stop
            .borrow_mut()
            .press(button, targets, confirm, now());
        match press {
            // A protected one has no button, but the key still deserves an answer.
            Press::Nothing => {
                if let Some(why) = refusal(&self.data.borrow().apps, button) {
                    self.toast(&why);
                }
            }
            Press::Arm { generation } => {
                let weak = self.weak();
                glib::timeout_add_seconds_local_once(stop::ARM_SECS as u32, move || {
                    if let Some(this) = weak.upgrade() {
                        this.stop.borrow_mut().expire(generation);
                        this.render();
                    }
                });
            }
            Press::Send(ids) => self.send_stop(ids),
        }
        self.render();
    }

    fn send_stop(self: &Rc<Self>, ids: Vec<ProcId>) {
        let Some(daemon) = self.daemon() else { return };
        self.stop.borrow_mut().sent(&ids, now());
        let freed = self.memory_of(&ids);
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let results = daemon.stop(&ids).await;
            let Some(this) = weak.upgrade() else { return };
            match results {
                Ok(results) => {
                    this.tell_what_stopped(&results, &freed);
                    let refused = this.stop.borrow_mut().results(&results);
                    if let Some(message) = refused {
                        this.toast(&message);
                    }
                }
                Err(error) => {
                    this.stop.borrow_mut().abandon(&ids);
                    this.toast(&match error {
                        Error::Absent => "Not stopped: the service isn’t running".to_string(),
                        Error::Failed(message) => format!("Not stopped: {message}"),
                    });
                }
            }
            this.render();
            this.refresh();
        });
    }

    /// Each of `ids` with its name and memory, while they are still listed.
    fn memory_of(&self, ids: &[ProcId]) -> Vec<(ProcId, String, u64)> {
        let data = self.data.borrow();
        data.apps
            .apps
            .iter()
            .flat_map(|a| a.processes.iter().map(move |p| (a, p)))
            .filter(|(_, p)| ids.contains(&p.id))
            .map(|(a, p)| (p.id, a.name.clone(), p.rss + p.swap))
            .collect()
    }

    fn tell_what_stopped(&self, results: &[StopResult], freed: &[(ProcId, String, u64)]) {
        let stopped: Vec<&(ProcId, String, u64)> = freed
            .iter()
            .filter(|(id, ..)| {
                results
                    .iter()
                    .any(|r| r.id == *id && r.outcome == StopOutcome::Signalled)
            })
            .collect();
        if let Some((_, name, _)) = stopped.first() {
            let bytes = stopped.iter().map(|(.., b)| b).sum();
            let message = format!("Stopped {name}, {} freed", format::bytes(bytes));
            self.toast(&message);
        }
    }
}

/// Why Stop does nothing on this one.
fn refusal(apps: &AppList, button: Button) -> Option<String> {
    apps.apps.iter().find_map(|app| {
        let why = app.protected.as_ref()?;
        let name = match button {
            Button::App(root) => app
                .processes
                .first()
                .filter(|p| p.id == root)
                .map(|_| &app.name),
            Button::Process(id) => app.processes.iter().find(|p| p.id == id).map(|p| &p.name),
        }?;
        Some(format!("{name} cannot be stopped: {why}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    #[test]
    fn a_protected_one_says_why_and_others_say_nothing() {
        let mut apps = fixtures::apps();
        let root = apps.apps[0].processes[0].id;
        apps.apps[0].protected = None;
        assert_eq!(refusal(&apps, Button::App(root)), None);
        apps.apps[0].protected = Some("system service".into());
        let said = refusal(&apps, Button::Process(root)).unwrap();
        assert!(
            said.ends_with("cannot be stopped: system service"),
            "{said}"
        );
        assert!(refusal(&apps, Button::App(root)).is_some());
    }
}
