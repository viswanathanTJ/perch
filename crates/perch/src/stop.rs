//! Stop: arm, confirm, send, then wait for the processes to leave.
use perch_proto::{AppList, ProcId, StopOutcome, StopResult};
use std::collections::{HashMap, HashSet};

/// How long "Sure?" stays up.
pub const ARM_SECS: u64 = 3;
/// A second press sooner than this is a double click, not a confirmation.
pub const CONFIRM_AFTER_SECS: f64 = 0.5;
/// SIGKILL follows after 4 s; anything still listed after this is reported.
pub const STOPPING_SECS: f64 = 6.0;

/// Which Stop button, named by the process it stands beside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// An app's, named by its root process.
    App(ProcId),
    /// One process of an app.
    Process(ProcId),
}

/// What an app's button would stop. Nothing for a protected app, or one that has gone.
pub fn app_targets(list: &AppList, root: ProcId) -> Vec<ProcId> {
    list.apps
        .iter()
        .find(|a| a.processes.first().is_some_and(|p| p.id == root))
        .filter(|a| a.protected.is_none())
        .map_or_else(Vec::new, |a| a.processes.iter().map(|p| p.id).collect())
}

/// What one process's button would stop. Its identity holds its start time, so a PID
/// used again never matches.
pub fn process_targets(list: &AppList, id: ProcId) -> Vec<ProcId> {
    let alive = list
        .apps
        .iter()
        .filter(|a| a.protected.is_none())
        .flat_map(|a| &a.processes)
        .any(|p| p.id == id);
    alive.then_some(id).into_iter().collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Armed {
    pub button: Button,
    pub targets: Vec<ProcId>,
    at: f64,
    /// Every key that could confirm has been up since arming.
    released: bool,
    /// Tells a late timer that it belongs to an earlier arming.
    pub generation: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    Nothing,
    Arm { generation: u64 },
    Send(Vec<ProcId>),
}

#[derive(Debug, Default)]
pub struct Stop {
    armed: Option<Armed>,
    generation: u64,
    /// Process to the time Stop was sent.
    pending: HashMap<ProcId, f64>,
    /// The keys now down among those that press Stop: Delete, Enter and space.
    held: HashSet<u32>,
}

impl Stop {
    pub fn armed(&self) -> Option<Button> {
        self.armed.as_ref().map(|a| a.button)
    }

    /// Returns false for a key that is already down, which is one held and repeating.
    pub fn key_down(&mut self, key: u32) -> bool {
        self.held.insert(key)
    }

    pub fn key_up(&mut self, key: u32) {
        self.held.remove(&key);
        if let Some(armed) = self.armed.as_mut().filter(|_| self.held.is_empty()) {
            armed.released = true;
        }
    }

    /// The window lost the keyboard, so releases may never arrive. Nothing counts as
    /// released by this.
    pub fn keys_lost(&mut self) {
        self.held.clear();
    }

    /// The first press captures what to stop, and the second sends exactly that. The
    /// second counts only after a pause, and after the key that armed it came up.
    pub fn press(
        &mut self,
        button: Button,
        targets: Vec<ProcId>,
        confirm: bool,
        now: f64,
    ) -> Press {
        if self
            .armed
            .as_ref()
            .is_some_and(|a| a.button == button && (now - a.at < CONFIRM_AFTER_SECS || !a.released))
        {
            return Press::Nothing;
        }
        if let Some(armed) = self.armed.take_if(|a| a.button == button) {
            return Press::Send(armed.targets);
        }
        if targets.is_empty() {
            return Press::Nothing;
        }
        if !confirm {
            return Press::Send(targets);
        }
        self.generation += 1;
        self.armed = Some(Armed {
            button,
            targets,
            at: now,
            released: self.held.is_empty(),
            generation: self.generation,
        });
        Press::Arm {
            generation: self.generation,
        }
    }

    pub fn expire(&mut self, generation: u64) {
        self.armed.take_if(|a| a.generation == generation);
    }

    pub fn disarm(&mut self) {
        self.armed = None;
    }

    pub fn sent(&mut self, ids: &[ProcId], at: f64) {
        self.pending.extend(ids.iter().map(|&id| (id, at)));
    }

    pub fn stopping(&self) -> HashSet<ProcId> {
        self.pending.keys().copied().collect()
    }

    /// Takes the daemon's answer and returns what to tell the user about refusals.
    pub fn results(&mut self, results: &[StopResult]) -> Option<String> {
        let (mut protected, mut failed) = (0, 0);
        for result in results {
            match result.outcome {
                StopOutcome::Signalled | StopOutcome::AlreadyGone => continue,
                StopOutcome::Protected => protected += 1,
                StopOutcome::Failed => failed += 1,
            }
            self.pending.remove(&result.id);
        }
        let mut parts = Vec::new();
        if protected > 0 {
            parts.push(format!("{protected} protected"));
        }
        if failed > 0 {
            parts.push(format!("{failed} failed"));
        }
        (!parts.is_empty()).then(|| format!("Not stopped: {}", parts.join(", ")))
    }

    /// Forgets the request for `ids`, for when the daemon never answered.
    pub fn abandon(&mut self, ids: &[ProcId]) {
        for id in ids {
            self.pending.remove(id);
        }
    }

    /// Clears processes that are gone. Returns how many were given up on.
    pub fn observe(&mut self, listed: &HashSet<ProcId>, now: f64) -> usize {
        self.pending.retain(|id, _| listed.contains(id));
        let before = self.pending.len();
        self.pending.retain(|_, at| now - *at < STOPPING_SECS);
        before - self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    fn id(pid: u32) -> ProcId {
        ProcId { pid, start: 1 }
    }

    const FIRST: Button = Button::App(ProcId { pid: 1, start: 1 });
    const SECOND: Button = Button::App(ProcId { pid: 2, start: 1 });

    fn one() -> Vec<ProcId> {
        vec![id(1)]
    }

    #[test]
    fn stop_needs_two_presses_unless_confirm_is_off() {
        let mut stop = Stop::default();
        assert!(matches!(
            stop.press(FIRST, one(), true, 1.0),
            Press::Arm { .. }
        ));
        assert_eq!(stop.press(FIRST, one(), true, 2.0), Press::Send(one()));
        assert_eq!(stop.press(FIRST, one(), false, 3.0), Press::Send(one()));
    }

    #[test]
    fn a_double_click_does_not_confirm() {
        let mut stop = Stop::default();
        stop.press(FIRST, one(), true, 1.0);
        assert_eq!(stop.press(FIRST, one(), true, 1.2), Press::Nothing);
        assert_eq!(stop.armed(), Some(FIRST));
        assert_eq!(stop.press(FIRST, one(), true, 1.6), Press::Send(one()));
    }

    #[test]
    fn a_stale_timer_leaves_a_newer_arming_alone() {
        let mut stop = Stop::default();
        let Press::Arm { generation: first } = stop.press(FIRST, one(), true, 4.0) else {
            panic!()
        };
        stop.disarm();
        stop.press(FIRST, one(), true, 5.0);
        stop.expire(first);
        assert_eq!(stop.armed(), Some(FIRST));
    }

    #[test]
    fn only_what_was_captured_is_stopped() {
        let mut stop = Stop::default();
        stop.press(FIRST, one(), true, 8.0);
        assert_eq!(
            stop.press(FIRST, vec![id(1), id(99)], true, 9.0),
            Press::Send(one())
        );
    }

    /// What a held Delete or Enter looks like: the same key pressed again and again,
    /// long after the pause a confirmation needs, with no release in between.
    #[test]
    fn a_held_key_never_confirms() {
        const DELETE: u32 = 119;
        let mut stop = Stop::default();
        assert!(stop.key_down(DELETE));
        assert!(matches!(
            stop.press(FIRST, one(), true, 1.0),
            Press::Arm { .. }
        ));
        for tick in 1..40 {
            assert!(!stop.key_down(DELETE), "a repeat looked like a new press");
            let at = 1.0 + f64::from(tick) * 0.1;
            assert_eq!(stop.press(FIRST, one(), true, at), Press::Nothing);
        }
        stop.key_up(DELETE);
        assert!(stop.key_down(DELETE));
        assert_eq!(stop.press(FIRST, one(), true, 6.0), Press::Send(one()));
    }

    #[test]
    fn a_click_does_not_confirm_while_the_arming_key_is_down() {
        let mut stop = Stop::default();
        stop.key_down(36);
        stop.press(FIRST, one(), true, 1.0);
        assert_eq!(stop.press(FIRST, one(), true, 2.0), Press::Nothing);
        stop.keys_lost();
        assert_eq!(stop.press(FIRST, one(), true, 2.1), Press::Nothing);
        stop.key_down(36);
        stop.key_up(36);
        assert_eq!(stop.press(FIRST, one(), true, 2.2), Press::Send(one()));
    }

    #[test]
    fn protected_and_ended_apps_are_never_targeted() {
        let list = fixtures::apps();
        let root = |i: usize| list.apps[i].processes[0].id;
        assert_eq!(app_targets(&list, root(0)).len(), 3);
        assert!(app_targets(&list, root(1)).is_empty());
        assert!(process_targets(&list, list.apps[1].processes[0].id).is_empty());
        let reused = ProcId {
            start: root(0).start + 1,
            ..root(0)
        };
        assert!(app_targets(&list, reused).is_empty());
        assert!(process_targets(&list, reused).is_empty());
        assert_eq!(process_targets(&list, root(0)), [root(0)]);
    }

    #[test]
    fn one_button_does_not_confirm_the_other() {
        let mut stop = Stop::default();
        stop.press(FIRST, one(), true, 10.0);
        assert!(matches!(
            stop.press(SECOND, one(), true, 11.0),
            Press::Arm { .. }
        ));
    }

    #[test]
    fn stopping_clears_on_exit_refusal_or_timeout() {
        let mut stop = Stop::default();
        stop.sent(&[id(1), id(2), id(3)], 10.0);
        let message = stop.results(&[StopResult {
            id: id(3),
            outcome: StopOutcome::Protected,
        }]);
        assert_eq!(message.as_deref(), Some("Not stopped: 1 protected"));
        assert_eq!(stop.observe(&HashSet::from([id(2)]), 11.0), 0);
        assert_eq!(stop.stopping(), HashSet::from([id(2)]));
        assert_eq!(stop.observe(&HashSet::from([id(2)]), 17.0), 1);
        assert!(stop.stopping().is_empty());
    }
}
