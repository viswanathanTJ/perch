//! The three sections.
use super::form::{act_as_one, name_it, row, segments, Form};
use super::items::item_table;
use crate::settings as logic;
use crate::ui::preview::Preview;
use adw::prelude::*;
use gtk::glib;
use perch_proto::*;
use std::cell::Cell;
use std::rc::Rc;

fn group(title: &str, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    rows.iter().for_each(|r| group.add(*r));
    group
}

fn page(spacing: i32) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, spacing);
    page.set_margin_top(6);
    page.set_margin_bottom(18);
    page.set_margin_start(20);
    page.set_margin_end(20);
    page
}

/// Two columns that never reflow: a long subtitle would collapse them.
fn columns(left: &[adw::PreferencesGroup], right: &[adw::PreferencesGroup]) -> gtk::Box {
    let columns = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    columns.set_homogeneous(true);
    for groups in [left, right] {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
        column.set_valign(gtk::Align::Start);
        groups.iter().for_each(|g| column.append(g));
        columns.append(&column);
    }
    columns
}

pub(super) fn top_bar(form: &Form, preview: &Preview) -> gtk::Box {
    let plain = gtk::Button::new();
    let chosen = form.clone();
    let numbers: Rc<Cell<bool>> = Rc::default();
    let on = numbers.clone();
    plain.connect_clicked(move |_| {
        let on = !on.get();
        chosen.edit(|c| logic::set_numbers_only(c, on));
    });
    let shown = plain.clone();
    form.on_sync(move |c| {
        numbers.set(logic::numbers_only(c));
        shown.set_label(if numbers.get() {
            "Show icons and names"
        } else {
            "Hide icons and names"
        });
    });

    let lines = form.segmented(
        "Network speed lines",
        &[(true, "Two"), (false, "One")],
        |c| c.network.two_lines,
        |c, v| c.network.two_lines = v,
    );
    let units = form.segmented(
        "Units",
        &[
            (RateUnit::Short, "K/s"),
            (RateUnit::Bytes, "KB/s"),
            (RateUnit::Bits, "Kb/s"),
        ],
        |c| c.network.unit,
        |c, v| c.network.unit = v,
    );
    let decimals = form.segmented(
        "Decimals",
        &[(0u8, "0"), (1, "1"), (2, "2")],
        |c| c.network.decimals,
        |c, v| c.network.decimals = v,
    );
    let swap = form.spin(
        "Swap shows above, percent",
        (0.0, 100.0),
        |c| c.bar.swap_above,
        |c, v| c.bar.swap_above = v,
    );

    let rows = form.spin(
        "Apps in the hover lists",
        (1.0, 20.0),
        |c| c.bar.top_apps.into(),
        |c, v| c.bar.top_apps = v as u32,
    );
    let ring = form.segmented(
        "The health ring shows",
        &[
            (RingShows::Health, "Health"),
            (RingShows::Latency, "Latency"),
            (RingShows::Bandwidth, "Speed"),
            (RingShows::Wifi, "Wi-Fi"),
        ],
        |c| c.ring,
        |c, v| c.ring = v,
    );
    let refresh: Vec<(u32, &str)> = logic::REFRESH_SECS
        .into_iter()
        .zip(["1 s", "2 s", "5 s"])
        .collect();
    let interval = form.segmented(
        "Refresh every",
        &refresh,
        |c| c.refresh_secs,
        |c, v| c.refresh_secs = v,
    );
    let interval = row("Refresh every", "", &interval);
    // A hand-set value matches no segment, so name it.
    let named = interval.clone();
    form.on_sync(move |c| {
        named.set_subtitle(&if logic::REFRESH_SECS.contains(&c.refresh_secs) {
            String::new()
        } else {
            format!("now {} s", c.refresh_secs)
        });
    });
    let login = form.switch(
        "Start Perch at login",
        |c| c.start_at_login,
        |c, v| c.start_at_login = v,
    );

    let left = group(
        "",
        &[
            row("Plain numbers", "", &plain).upcast_ref(),
            row("Speed lines", "", &lines).upcast_ref(),
            row("Speed units", "", &units).upcast_ref(),
            row("Decimals", "", &decimals).upcast_ref(),
            row("Swap shows above %", "", &swap).upcast_ref(),
        ],
    );
    let right = group(
        "",
        &[
            row("Rows in hover lists", "", &rows).upcast_ref(),
            row("Health ring", "", &ring).upcast_ref(),
            interval.upcast_ref(),
            row("Start Perch at login", "", &login).upcast_ref(),
        ],
    );

    let table = item_table(form);
    table.add_css_class("card");
    let page = page(12);
    page.append(&preview.widget);
    page.append(&table);
    page.append(&columns(&[left], &[right]));
    page
}

fn accent_swatches(form: &Form) -> gtk::Box {
    let swatches = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
    for (i, (hex, name)) in logic::ACCENTS.into_iter().enumerate() {
        let button = gtk::ToggleButton::new();
        button.add_css_class("swatch");
        button.add_css_class(&format!("swatch-{i}"));
        button.set_group(buttons.first());
        button.set_tooltip_text(Some(name));
        name_it(&button, &format!("{name} accent"));
        let form = form.clone();
        button.connect_toggled(move |b| {
            if b.is_active() {
                form.edit(|c| c.accent = hex.to_string());
            }
        });
        swatches.append(&button);
        buttons.push(button);
    }
    act_as_one(&swatches, &buttons);
    form.on_sync(move |c| {
        for ((hex, _), button) in logic::ACCENTS.iter().zip(&buttons) {
            button.set_active(c.accent.eq_ignore_ascii_case(hex));
        }
    });
    swatches
}

fn glass_scale(form: &Form) -> gtk::Scale {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_increments(5.0, 20.0);
    scale.set_digits(0);
    scale.set_size_request(260, -1);
    name_it(&scale, "Glass");
    super::form::ignore_wheel(scale.upcast_ref());
    let chosen = form.clone();
    scale.connect_value_changed(move |s| chosen.edit(|c| c.glass = s.value().round() as u8));
    let shown = scale.clone();
    form.on_sync(move |c| shown.set_value(c.glass.into()));
    scale
}

/// One column of groups, for the section of short ones.
pub(super) fn general(groups: &[adw::PreferencesGroup]) -> adw::Clamp {
    let page = page(12);
    groups.iter().for_each(|g| page.append(g));
    adw::Clamp::builder().maximum_size(640).child(&page).build()
}

pub(super) fn appearance(form: &Form) -> adw::PreferencesGroup {
    let theme = form.segmented(
        "Theme",
        &[
            (Theme::System, "System"),
            (Theme::Light, "Light"),
            (Theme::Dark, "Dark"),
        ],
        |c| c.theme,
        |c, v| c.theme = v,
    );
    let background = form.segmented(
        "Background",
        &[
            (Background::Dusk, "Dusk"),
            (Background::Forest, "Forest"),
            (Background::Ember, "Ember"),
            (Background::Plain, "Plain"),
        ],
        |c| c.background,
        |c, v| c.background = v,
    );
    let glass = glass_scale(form);
    let accent = accent_swatches(form);
    let compact = form.switch("Compact mode", |c| c.compact, |c, v| c.compact = v);
    let cards = gtk::Button::with_label("Edit cards");
    let window = form.window.clone();
    cards.connect_clicked(move |_| {
        if let Some(window) = window.upgrade() {
            window.edit_cards();
        }
    });
    group(
        "Appearance",
        &[
            row("Theme", "for the window and the hover panels", &theme).upcast_ref(),
            row("Background", "behind the window’s cards", &background).upcast_ref(),
            row("Glass", "how much the cards stand out", &glass).upcast_ref(),
            row("Accent colour", "", &accent).upcast_ref(),
            row("Compact mode", "tighter rows in the window", &compact).upcast_ref(),
            row("Overview cards", "add, hide, move or widen them", &cards).upcast_ref(),
        ],
    )
}

/// The controls that show and ask for Keep awake. The state is the daemon's, not a setting.
pub(super) struct KeepAwake {
    choices: Vec<gtk::ToggleButton>,
    screen: gtk::CheckButton,
    status: gtk::Label,
    /// The length last asked for here, to keep its button lit.
    picked: Rc<Cell<Option<u32>>>,
    until: Rc<Cell<Option<Option<u64>>>>,
    /// What is on screen, so a reading that changes nothing cannot undo a click.
    seen: Cell<Option<Option<Awake>>>,
}

impl KeepAwake {
    /// The next reading is shown even if it says the same as the last.
    pub(super) fn forget(&self) {
        self.seen.set(None);
    }

    pub(super) fn show(&self, awake: Option<Awake>, now: u64) {
        if self.seen.replace(Some(awake)) == Some(awake) {
            return;
        }
        self.until.set(awake.map(|a| a.until));
        let chosen = logic::awake_choice(awake, self.picked.get(), now);
        for (i, button) in self.choices.iter().enumerate() {
            button.set_active(chosen == Some(i));
        }
        if let Some(awake) = awake {
            self.screen.set_active(awake.screen);
        }
        self.status.set_label(&status(awake));
    }
}

fn status(awake: Option<Awake>) -> String {
    let Some(awake) = awake else {
        return "The laptop sleeps as usual.".to_string();
    };
    let clock = awake
        .until
        .and_then(|u| glib::DateTime::from_unix_local(u as i64).ok())
        .and_then(|t| t.format("%H:%M").ok());
    let screen = if awake.screen {
        ", screen included"
    } else {
        ""
    };
    match clock {
        Some(clock) => format!("Kept awake until {clock}{screen}."),
        None => format!("Kept awake until you turn it off{screen}."),
    }
}

pub(super) fn keep_awake(form: &Form) -> (adw::PreferencesGroup, KeepAwake) {
    let mut labels = vec!["Off"];
    labels.extend(logic::AWAKE_FOR.iter().map(|(_, l)| *l));
    let (choices, buttons) = segments("Keep awake", &labels);
    choices.set_halign(gtk::Align::Center);
    let screen = gtk::CheckButton::with_label("Keep the screen on too");
    screen.set_halign(gtk::Align::Center);
    screen.set_active(form.window.upgrade().is_none_or(|w| w.keep_screen()));
    let status = gtk::Label::new(Some(&status(None)));
    status.add_css_class("dim-label");
    status.set_accessible_role(gtk::AccessibleRole::Status);

    let picked: Rc<Cell<Option<u32>>> = Rc::default();
    let until: Rc<Cell<Option<Option<u64>>>> = Rc::default();
    for (i, button) in buttons.iter().enumerate() {
        let (form, screen, picked) = (form.clone(), screen.clone(), picked.clone());
        button.connect_toggled(move |b| {
            if !b.is_active() || form.syncing.get() {
                return;
            }
            let request = i.checked_sub(1).map(|at| AwakeRequest {
                minutes: logic::AWAKE_FOR[at].0,
                screen: screen.is_active(),
            });
            picked.set(request.and_then(|r| r.minutes));
            if let Some(window) = form.window.upgrade() {
                window.request_awake(request);
            }
        });
    }
    let chosen = form.clone();
    let running = until.clone();
    screen.connect_toggled(move |check| {
        // Off keeps the choice for the next time; on sends what is left again.
        if let (false, Some(window)) = (chosen.syncing.get(), chosen.window.upgrade()) {
            window.set_keep_screen(check.is_active());
        }
        let (false, Some(until)) = (chosen.syncing.get(), running.get()) else {
            return;
        };
        let request = AwakeRequest {
            minutes: until.map(|u| logic::minutes_left(u, super::glib_now())),
            screen: check.is_active(),
        };
        if let Some(window) = chosen.window.upgrade() {
            window.request_awake(Some(request));
        }
    });

    let note = gtk::Label::new(Some(
        "Stops the laptop from sleeping during a download, build or talk.",
    ));
    note.set_wrap(true);
    let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    card.add_css_class("card");
    card.add_css_class("awake");
    for child in [
        note.upcast_ref::<gtk::Widget>(),
        choices.upcast_ref(),
        screen.upcast_ref(),
        status.upcast_ref(),
    ] {
        card.append(child);
    }
    let section = group("Keep awake", &[card.upcast_ref()]);
    let awake = KeepAwake {
        choices: buttons,
        screen,
        status,
        picked,
        until,
        seen: Cell::new(Some(None)),
    };
    // Off until the daemon says otherwise; nothing is sent for showing it.
    form.syncing.set(true);
    awake.choices[0].set_active(true);
    form.syncing.set(false);
    (section, awake)
}

pub(super) fn advanced() -> adw::PreferencesGroup {
    let unlock = gtk::Button::with_label("Unlock…");
    // Insensitive until the window has the action.
    unlock.set_action_name(Some("win.unlock-admin"));
    let row = row(
        "Drive health and processor watts",
        "These need administrator access. GNOME asks for your password, not Perch. \
         Perch only reads, and only while its window is open.",
        &unlock,
    );
    row.set_subtitle_lines(0);
    group("Administrator access", &[row.upcast_ref()])
}

pub(super) fn rules(form: &Form) -> gtk::Box {
    let limits = group(
        "Colour limits: amber, then red",
        &[
            form.limit("CPU", "percent", 100.0, |l| l.cpu, |l, v| l.cpu = v)
                .upcast_ref(),
            form.limit("RAM", "percent", 100.0, |l| l.ram, |l, v| l.ram = v)
                .upcast_ref(),
            form.limit("Swap", "percent", 100.0, |l| l.swap, |l, v| l.swap = v)
                .upcast_ref(),
            form.limit("Disk", "percent", 100.0, |l| l.disk, |l, v| l.disk = v)
                .upcast_ref(),
            form.limit(
                "Latency",
                "ms",
                5000.0,
                |l| l.latency_ms,
                |l, v| l.latency_ms = v,
            )
            .upcast_ref(),
        ],
    );

    let check = form.switch(
        "Check the connection",
        |c| c.probe.enabled,
        |c, v| c.probe.enabled = v,
    );
    let interval = form.spin(
        "Seconds between checks",
        (2.0, 600.0),
        |c| c.probe.interval_secs.into(),
        |c, v| c.probe.interval_secs = v as u32,
    );
    let probe = group(
        "Internet health check",
        &[
            row(
                "Check the connection",
                "off stops all traffic Perch makes by itself",
                &check,
            )
            .upcast_ref(),
            form.entry(
                "Server (host:port)",
                |c| &c.probe.target,
                |c, v| c.probe.target = v,
            )
            .upcast_ref(),
            form.entry(
                "Name to look up",
                |c| &c.probe.dns_name,
                |c, v| c.probe.dns_name = v,
            )
            .upcast_ref(),
            row("Seconds between checks", "", &interval).upcast_ref(),
        ],
    );

    let confirm = form.switch(
        "Confirm before stopping",
        |c| c.confirm_stop,
        |c, v| c.confirm_stop = v,
    );
    let stopping = group(
        "Stopping apps",
        &[row("Confirm before stopping", "Stop turns into Sure?", &confirm).upcast_ref()],
    );
    stopping.set_description(Some(
        "The desktop, security and VPN software are never stopped. Add others below.",
    ));
    for widget in form.names("Protected apps", |c| &c.protected, |c| &mut c.protected) {
        stopping.add(&widget);
    }

    let age = form.dropdown(
        "Minimum age",
        &logic::AGE_HOURS,
        logic::age_label,
        |c| c.idle.min_age_hours,
        |c, v| c.idle.min_age_hours = v,
    );
    let cpu = form.dropdown(
        "Idle means CPU below",
        &logic::IDLE_CPU,
        |v| format!("{v}%"),
        |c| c.idle.max_cpu,
        |c, v| c.idle.max_cpu = v,
    );
    let idle = group(
        "Idle and unused apps",
        &[
            row("Minimum age", "younger processes never count", &age).upcast_ref(),
            row("Idle means CPU below", "", &cpu).upcast_ref(),
        ],
    );
    for widget in form.names("Ignore list", |c| &c.idle.ignore, |c| &mut c.idle.ignore) {
        idle.add(&widget);
    }

    let page = page(12);
    page.append(&columns(&[limits, probe], &[stopping, idle]));
    page
}
