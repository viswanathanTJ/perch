//! Asking the daemon every two seconds and keeping what it says.
use super::*;
use crate::model::live;
use std::collections::HashSet;
use std::time::Duration;

/// How long after its last step a page counts as still.
const STILL_SECS: f64 = 0.2;
impl Window {
    pub(super) fn start(self: &Rc<Self>) {
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let daemon = Daemon::connect().await;
            let Some(this) = weak.upgrade() else { return };
            match daemon {
                Ok(daemon) => this.connected(daemon),
                Err(_) => this.body.set_visible_child_name("absent"),
            }
        });
        let weak = self.weak();
        glib::timeout_add_seconds_local(REFRESH_SECS, move || match weak.upgrade() {
            Some(this) => {
                this.refresh();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
    }

    pub(super) fn connected(self: &Rc<Self>, daemon: Daemon) {
        let weak = self.weak();
        let changed = daemon.on_config_changed(move |config| {
            if let Some(this) = weak.upgrade() {
                this.remote_config(config);
            }
        });
        self.signals.borrow_mut().push(changed);
        let weak = self.weak();
        daemon.on_appeared(move || {
            if let Some(this) = weak.upgrade() {
                // It may be another version: ask for everything again.
                this.hardware_fetched.set(None);
                this.ranged_fetched.set(None);
                this.live_fetched.set(None);
                this.unrecorded.set(false);
                this.load_config();
                this.refresh();
            }
        });
        self.daemon.replace(Some(daemon));
        self.load_config();
        self.refresh();
    }

    pub(in crate::ui) fn daemon(&self) -> Option<Daemon> {
        self.daemon.borrow().clone()
    }

    pub(super) fn visible_to_user(&self) -> bool {
        let minimized = self
            .window
            .surface()
            .and_downcast::<gdk::Toplevel>()
            .is_some_and(|t| t.state().contains(gdk::ToplevelState::MINIMIZED));
        self.window.is_visible() && !self.window.is_suspended() && !minimized
    }

    /// Asks for what is on screen. A hidden window asks for and draws nothing.
    pub(super) fn refresh(self: &Rc<Self>) {
        let Some(daemon) = self.daemon() else { return };
        if !self.visible_to_user() {
            return;
        }
        self.refresh_hardware(&daemon);
        self.ask_admin();
        if self.fetching.replace(true) {
            self.fetch_again.set(true);
            return;
        }
        // History is large, so it is asked for only when a graph on screen needs it: at
        // first, on a new range, and now and then after.
        let graphs = self.shows_graphs();
        let age = |at: &Cell<Option<f64>>| at.get().map_or(f64::INFINITY, |at| now() - at);
        let live_due = !self.unrecorded.get()
            && (self.live_fetched.get().is_none()
                || graphs && age(&self.live_fetched) >= LIVE_SECS);
        let range = self.range.get();
        let point = range.seconds() as f64 / HISTORY_POINTS as f64;
        let ranged_due = !self.unrecorded.get()
            && graphs
            && range != Range::FiveMinutes
            && age(&self.ranged_fetched) >= point;
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let fetched = fetch(&daemon).await;
            let live = match live_due {
                true => Some(daemon.history(Range::FiveMinutes).await),
                false => None,
            };
            let ranged = match ranged_due {
                true => Some((range, daemon.history(range).await)),
                false => None,
            };
            let Some(this) = weak.upgrade() else { return };
            this.fetching.set(false);
            {
                let mut histories = this.histories.borrow_mut();
                if let Some(Ok(live)) = live {
                    this.unrecorded.set(live.is_none());
                    histories.live = live;
                    this.live_fetched.set(Some(now()));
                }
                if let Some((range, Ok(ranged))) = ranged {
                    if range == this.range.get() {
                        histories.ranged = ranged;
                        this.ranged_fetched.set(Some(now()));
                    }
                }
            }
            this.apply(fetched);
            if this.fetch_again.replace(false) {
                this.refresh();
            }
        });
    }

    /// Whether the page has graphs of its own, beyond the sidebar's small ones.
    fn shows_graphs(&self) -> bool {
        let page = self.page.get();
        let apps = self.apps_page.get();
        page == Page::Overview
            || page.resource().is_some()
            || page == Page::Apps && apps.is_some_and(|a| a.table.has_open())
    }

    /// Moves the five minute graphs on with what was just read.
    fn advance_history(&self) {
        let data = self.data.borrow();
        let hardware = self.hardware.borrow();
        // Apps and Processes have it read less often. Until the next reading the last one
        // stands, as it does in the service's own history, rather than leave a gap.
        let kept_for = HARDWARE_SIDEBAR_SECS + 2.0 * f64::from(REFRESH_SECS);
        let read_lately = |at: f64| now() - at < kept_for;
        let reading = live::Reading {
            totals: &data.totals,
            apps: &data.apps,
            hardware: hardware
                .get()
                .filter(|_| self.hardware_fetched.get().is_some_and(read_lately)),
        };
        let now_ms = (glib::real_time() / 1000).max(0) as u64;
        if let Some(history) = &mut self.histories.borrow_mut().live {
            if !live::advance(history, now_ms, &reading) {
                // Too long away, as after being hidden: the next tick asks again, and
                // what is drawn stays until then.
                self.live_fetched.set(None);
            }
        }
    }

    /// Apart from the rest, so that an older service without it changes nothing else.
    fn refresh_hardware(self: &Rc<Self>, daemon: &Daemon) {
        let page = self.page.get();
        let shows = page == Page::Overview || page.resource().is_some();
        let every = match &*self.hardware.borrow() {
            _ if shows => HARDWARE_SECS,
            HardwareState::Waiting => HARDWARE_SECS,
            // The sidebar has a figure for it, and nothing else does.
            HardwareState::Ready(hardware) if !hardware.gpus.is_empty() => HARDWARE_SIDEBAR_SECS,
            _ => f64::INFINITY,
        };
        let recent = self
            .hardware_fetched
            .get()
            .is_some_and(|at| now() - at < every);
        if recent || self.hardware_fetching.replace(true) {
            return;
        }
        let (daemon, weak) = (daemon.clone(), self.weak());
        glib::spawn_future_local(async move {
            let answer = daemon.hardware().await;
            let Some(this) = weak.upgrade() else { return };
            this.hardware_fetching.set(false);
            let state = match answer {
                Ok(Some(hardware)) => HardwareState::Ready(Box::new(hardware)),
                Ok(None) => HardwareState::Unsupported,
                // What was read last stays; the next tick asks again.
                Err(_) => return,
            };
            this.hardware_fetched.set(Some(now()));
            this.hardware.replace(state);
            this.hardware_arrived();
        });
    }

    fn hardware_arrived(self: &Rc<Self>) {
        let page = self.page.get();
        let listed = {
            let totals = &self.data.borrow().totals;
            self.hardware.borrow().lists(page, totals, page)
        };
        if !listed {
            // Asked for by name, and the machine has none.
            self.show_page(Page::Overview);
            return;
        }
        self.render_when_still();
    }

    pub(in crate::ui) fn scrolling(&self) {
        self.scrolled.set(Some(now()));
    }

    /// New figures come every two seconds, and laying a long table out again takes longer
    /// than a frame. A page that is moving shows them once it stops.
    fn render_when_still(self: &Rc<Self>) {
        let moving = |w: &Window| w.scrolled.get().is_some_and(|at| now() - at < STILL_SECS);
        if !moving(self) {
            self.render();
            return;
        }
        if self.waiting.replace(true) {
            return;
        }
        let weak = self.weak();
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if moving(&this) {
                return glib::ControlFlow::Continue;
            }
            this.waiting.set(false);
            this.render();
            glib::ControlFlow::Break
        });
    }

    pub(super) fn apply(self: &Rc<Self>, fetched: Result<Fetched, Error>) {
        let fetched = match fetched {
            Ok(fetched) => fetched,
            Err(Error::Absent) => {
                self.body.set_visible_child_name("absent");
                self.stop.borrow_mut().disarm();
                return;
            }
            Err(Error::Failed(message)) => {
                self.toast(&format!("The service reported an error: {message}"));
                return;
            }
        };
        self.body.set_visible_child_name("main");
        let at = now();
        self.updated.set(Some(at));
        if self.config.borrow().current().is_none() {
            self.load_config();
        }
        let listed: HashSet<ProcId> = fetched
            .apps
            .apps
            .iter()
            .flat_map(|a| &a.processes)
            .map(|p| p.id)
            .collect();
        {
            let mut data = self.data.borrow_mut();
            data.totals = fetched.totals;
            data.apps = fetched.apps;
            if let Some(reading) = &*self.admin_reading.borrow() {
                crate::model::admin::overlay(&mut data.apps, reading);
            }
        }
        let left = self.stop.borrow_mut().observe(&listed, at);
        if left > 0 {
            self.toast(&format!(
                "Still running after Stop: {}",
                format::processes(left)
            ));
        }
        self.advance_history();
        self.render_when_still();
    }
}

async fn fetch(daemon: &Daemon) -> Result<Fetched, Error> {
    Ok(Fetched {
        totals: daemon.totals().await?,
        apps: daemon.apps().await?,
    })
}
