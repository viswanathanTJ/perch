//! Drawing the sidebar, the header and the page on screen from what was fetched.
use super::*;
use crate::model::palette::Ink;

impl Window {
    pub(in crate::ui) fn render(self: &Rc<Self>) {
        self.render_sidebar();
        self.render_header();
        self.render_page();
        if let Some(preferences) = self.preferences.borrow().as_ref() {
            let config = self.config.borrow().current().cloned().unwrap_or_default();
            preferences.update_preview(&config, &self.data.borrow().totals);
        }
    }

    fn render_page(&self) {
        let page = self.page.get();
        let config = self.config.borrow().current().cloned().unwrap_or_default();
        let editing = self.window.lookup_action("edit-cards");
        let editing = editing.and_then(|a| a.downcast::<gio::SimpleAction>().ok());
        let editing = editing.and_then(|a| a.state()).and_then(|s| s.get());
        let data = self.data.borrow();
        let hardware = self.hardware.borrow();
        let histories = self.histories.borrow();
        let stop = self.stop.borrow();
        let history = match self.range.get() {
            Range::FiveMinutes => histories.live.as_ref(),
            Range::Hour | Range::TwelveHours => histories.ranged.as_ref(),
        };
        let admin = self.admin_reading.borrow();
        let snapshot = Snapshot {
            totals: &data.totals,
            apps: &data.apps,
            hardware: &hardware,
            admin: admin.as_ref(),
            history,
            unrecorded: self.unrecorded.get(),
            config: &config,
            units: self.units.get(),
            armed: stop.armed(),
            stopping: stop.stopping(),
            home: &self.home,
            editing: editing.unwrap_or(false),
            stacked: self.stacked.get(),
        };
        let filter = self.apps_filter.get();
        match page {
            Page::Overview => {
                if let Some(overview) = self.overview.get() {
                    overview.update(&snapshot, filter);
                }
            }
            Page::Apps => {
                if let Some(apps) = self.apps_page.get() {
                    apps.update(&snapshot, filter);
                }
            }
            Page::Processes => {
                if let Some(procs) = self.procs_page.get() {
                    procs.update(&snapshot, filter);
                }
            }
            _ => {
                if let Some(resource) = self.resources[page.index()].get() {
                    resource.update(&snapshot);
                }
            }
        }
    }

    fn render_header(&self) {
        let page = self.page.get();
        if self.title.text() != page.title() {
            self.title.set_text(page.title());
        }
        let graphs = !matches!(page, Page::Startup | Page::Installed);
        self.range_choice.set_visible(graphs);
        let overview = page == Page::Overview;
        self.awake_button.set_visible(overview);
        self.edit_button
            .set_visible(overview && self.edit_button.is_active());
        let awake = self.data.borrow().totals.awake;
        let words = match awake {
            None => "Keep awake for 1 hour".to_string(),
            Some(Awake { until: None, .. }) => "Awake until you turn it off".to_string(),
            Some(Awake {
                until: Some(at), ..
            }) => {
                let clock =
                    glib::DateTime::from_unix_local(at as i64).and_then(|t| t.format("%H:%M"));
                clock.map_or_else(|_| "Awake".to_string(), |t| format!("Awake until {t}"))
            }
        };
        if self.awake_button.tooltip_text().as_deref() != Some(words.as_str()) {
            self.awake_button.set_tooltip_text(Some(&words));
            self.awake_button
                .update_property(&[gtk::accessible::Property::Label(&words)]);
        }
        if awake.is_some() {
            self.awake_button.add_css_class("on");
        } else {
            self.awake_button.remove_css_class("on");
        }
    }

    pub(super) fn render_sidebar(&self) {
        let data = self.data.borrow();
        let hardware = self.hardware.borrow();
        let histories = self.histories.borrow();
        let current = self.page.get();
        for page in Page::ALL {
            let listed = hardware.lists(page, &data.totals, current);
            self.sidebar.show(page, listed);
        }
        self.sidebar
            .set_value(Page::Apps, &data.apps.apps.len().to_string());
        let processes = crate::model::procs::count(&data.apps);
        self.sidebar
            .set_value(Page::Processes, &processes.to_string());
        let totals = &data.totals;
        let percent = |part: u64, whole: u64| format!("{:.0}%", format::ratio(part, whole) * 100.0);
        let units = self.units.get();
        let rate = |v: f64| format::rate(v, units.rate, units.decimals);
        let values = [
            (Page::Cpu, format!("{:.0}%", totals.cpu.used)),
            (Page::Memory, percent(totals.mem_used, totals.mem_total)),
            (Page::Disk, rate(totals.disk_read + totals.disk_write)),
            (Page::Network, rate(totals.net_down + totals.net_up)),
        ];
        for (page, value) in values {
            self.sidebar.set_value(page, &value);
        }
        if let Some(temp) = totals.temp_c {
            self.sidebar
                .set_value(Page::Temperature, &format!("{temp:.0} °C"));
        }
        if let Some(battery) = totals.battery {
            self.sidebar
                .set_value(Page::Battery, &format!("{:.0}%", battery.charge_pct));
        }
        let gpu = hardware
            .get()
            .and_then(|h| h.gpus.iter().find_map(|g| g.busy_pct));
        self.sidebar.set_value(
            Page::Gpu,
            &gpu.map_or_else(String::new, |v| format!("{v:.0}%")),
        );
        let Some(live) = &histories.live else { return };
        let spark = |page: Page, values: &[Option<f32>], ink: Ink, max: f32| {
            if let Some(spark) = self.sidebar.spark(page) {
                spark.set(values, ink, max);
            }
        };
        let peak = |values: &[Option<f32>], floor: f32| {
            values.iter().flatten().fold(floor, |m, &v| m.max(v)) * 1.15
        };
        let sum = |a: &[Option<f32>], b: &[Option<f32>]| -> Vec<Option<f32>> {
            a.iter()
                .zip(b)
                .map(|(a, b)| a.zip(*b).map(|(a, b)| a + b))
                .collect()
        };
        spark(Page::Cpu, &live.cpu, Ink::Cpu, peak(&live.cpu, 40.0));
        let total = totals.mem_total.max(1) as f32;
        spark(Page::Memory, &live.mem_used, Ink::Memory, total);
        spark(Page::Gpu, &live.gpu, Ink::Gpu, peak(&live.gpu, 40.0));
        let disk = sum(&live.disk_read, &live.disk_write);
        spark(Page::Disk, &disk, Ink::Disk, peak(&disk, 500e3));
        let net = sum(&live.net_down, &live.net_up);
        spark(Page::Network, &net, Ink::Network, peak(&net, 500e3));
        if let Some(sensor) = live.temperatures.first() {
            spark(Page::Temperature, &sensor.values, Ink::Gpu, 100.0);
        }
        let watts = &live.battery_watts;
        spark(Page::Battery, watts, Ink::Battery, peak(watts, 5.0));
    }
}
