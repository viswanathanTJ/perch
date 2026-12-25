//! The main window: a sidebar of pages, asking the daemon every two seconds and drawing
//! what it says.
use super::apps::AppsCard;
use super::card::segmented;
use super::glass::Glass;
use super::installed::Installed;
use super::overview::Overview;
use super::preferences::Preferences;
use super::procs::ProcsPage;
use super::resource::ResourcePage;
use super::sidebar::Sidebar;
use super::snapshot::Snapshot;
use super::startup::Startup;
use super::theme::Accent;
use super::{about, search, theme};
use crate::cli;
use crate::daemon::{Daemon, Error};
use crate::format::{self, Units};
use crate::model::apps::Filter;
use crate::model::{HardwareState, Page};
use crate::settings::{ConfigSync, Next};
use crate::stop::{self, Button, Press, Stop};
use crate::topbar::TopBar;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use perch_proto::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

const REFRESH_SECS: u32 = 2;
/// A little under the refresh, so that one tick always asks and a page switch does not.
const HARDWARE_SECS: f64 = 1.5;
/// The same on a page that shows no more of it than the sidebar's GPU figure.
const HARDWARE_SIDEBAR_SECS: f64 = 10.0;
/// How often the five minute graphs, kept up here in between, are asked for again.
const LIVE_SECS: f64 = 60.0;
/// Below this width the sidebar shows icons alone.
const COMPACT_PX: f64 = 1080.0;
/// Below this width the header's buttons lose their words.
const NARROW_PX: f64 = 820.0;

#[derive(Default)]
struct Data {
    totals: Totals,
    apps: AppList,
}

struct Fetched {
    totals: Totals,
    apps: AppList,
}

/// What `GetHistory` said: the last five minutes, and the longer range on screen.
#[derive(Default)]
struct Histories {
    live: Option<History>,
    ranged: Option<History>,
}

mod actions;
mod admin;
mod awake;
mod keys;
mod navigate;
mod refresh;
mod render;
mod settings;
mod stopping;
mod topbar;

pub struct Window {
    pub window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    banner: adw::Banner,
    top_bar: Cell<TopBar>,
    body: gtk::Stack,
    sidebar: Sidebar,
    stack: gtk::Stack,
    holders: Vec<adw::Bin>,
    title: gtk::Label,
    range_choice: gtk::Box,
    awake_button: gtk::Button,
    edit_button: gtk::ToggleButton,

    page: Cell<Page>,
    range: Cell<Range>,
    /// Built when first shown.
    overview: OnceCell<Overview>,
    apps_page: OnceCell<AppsCard>,
    procs_page: OnceCell<Rc<ProcsPage>>,
    resources: [OnceCell<ResourcePage>; 12],
    startup: OnceCell<Startup>,
    installed: OnceCell<Installed>,
    apps_filter: Cell<Filter>,
    /// Apps' graphs on a resource page are one stack rather than one each.
    stacked: Cell<bool>,
    narrow: Cell<bool>,
    home: String,

    units: Rc<Cell<Units>>,
    accent: Accent,
    glass: Glass,

    daemon: RefCell<Option<Daemon>>,
    /// `perch-admin` while it runs, and what it last read.
    admin: RefCell<Option<Rc<admin::Helper>>>,
    admin_reading: RefCell<Option<AdminReading>>,
    signals: RefCell<Vec<gio::SignalSubscription>>,
    data: RefCell<Data>,
    pub(super) config: RefCell<ConfigSync>,
    stop: RefCell<Stop>,
    histories: RefCell<Histories>,
    hardware: RefCell<HardwareState>,
    preferences: RefCell<Option<Rc<Preferences>>>,
    /// When a page last scrolled, and whether a redraw waits for it to stop.
    scrolled: Cell<Option<f64>>,
    waiting: Cell<bool>,
    fetching: Cell<bool>,
    fetch_again: Cell<bool>,
    updated: Cell<Option<f64>>,
    hardware_fetched: Cell<Option<f64>>,
    hardware_fetching: Cell<bool>,
    ranged_fetched: Cell<Option<f64>>,
    live_fetched: Cell<Option<f64>>,
    open_preferences: Cell<bool>,
    /// The daemon is too old for `GetHistory`.
    unrecorded: Cell<bool>,
}

fn now() -> f64 {
    glib::monotonic_time() as f64 / 1e6
}

/// A header button with an icon and words, the words going when the window is narrow.
fn header_button(icon: &str, label: &str) -> (gtk::Button, adw::ButtonContent) {
    let content = adw::ButtonContent::builder()
        .icon_name(icon)
        .label(label)
        .build();
    let button = gtk::Button::builder().child(&content).build();
    button.add_css_class("glass-btn");
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    (button, content)
}

impl Window {
    pub fn new(app: &adw::Application) -> Rc<Window> {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Perch")
            .default_width(1280)
            .default_height(860)
            .width_request(640)
            .height_request(400)
            .build();
        window.add_css_class("glass-window");

        let sidebar = Sidebar::new();
        // Only the page on screen says how wide the window has to be.
        let stack = gtk::Stack::builder()
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();
        let holders: Vec<adw::Bin> = Page::ALL
            .into_iter()
            .map(|page| {
                let holder = adw::Bin::new();
                stack.add_named(&holder, Some(page.name()));
                holder
            })
            .collect();

        let header = adw::HeaderBar::new();
        header.add_css_class("flat");
        header.set_show_title(false);
        // One width for every page: the software renderer leaves bits of a longer title
        // behind when the label shrinks.
        let title = gtk::Label::builder().xalign(0.0).width_chars(11).build();
        title.add_css_class("glass-page-title");
        header.pack_start(&title);
        let (search_button, search_label) =
            header_button("system-search-symbolic", "Search  Ctrl K");
        search_button.set_action_name(Some("win.search"));
        search_button.set_tooltip_text(Some("Search everything (Ctrl+K)"));
        header.pack_start(&search_button);

        let gear = gtk::Button::from_icon_name("emblem-system-symbolic");
        gear.add_css_class("glass-btn");
        gear.set_action_name(Some("win.preferences"));
        gear.set_tooltip_text(Some("Preferences (Ctrl+,)"));
        gear.update_property(&[gtk::accessible::Property::Label("Preferences")]);
        // Editing starts in Preferences or the search. This ends it, and shows only then.
        let edit_button = gtk::ToggleButton::with_label("Done");
        edit_button.add_css_class("glass-btn");
        edit_button.set_tooltip_text(Some("Finish editing cards"));
        edit_button.set_action_name(Some("win.edit-cards"));
        let awake_button = gtk::Button::from_icon_name("perch-awake-symbolic");
        awake_button.add_css_class("glass-btn");
        awake_button.set_action_name(Some("win.awake-toggle"));
        let range_choice = segmented(
            "win.range",
            &[
                ("five-minutes", "5 min"),
                ("hour", "1 hour"),
                ("twelve-hours", "12 hours"),
            ],
            "Time shown",
        );
        for button in [&search_button, &gear, &awake_button] {
            button.set_valign(gtk::Align::Center);
        }
        edit_button.set_valign(gtk::Align::Center);
        header.pack_end(&gear);
        header.pack_end(&edit_button);
        header.pack_end(&awake_button);
        header.pack_end(&range_choice);

        let absent = adw::StatusPage::builder()
            .icon_name("network-offline-symbolic")
            .title("Perch’s background service isn’t running")
            .description("Start it with “systemctl --user start perchd”, then try again.")
            .build();
        let retry = gtk::Button::with_label("Retry");
        retry.set_halign(gtk::Align::Center);
        retry.add_css_class("pill");
        retry.add_css_class("suggested-action");
        retry.set_action_name(Some("win.retry"));
        absent.set_child(Some(&retry));
        let connecting = adw::StatusPage::builder().title("Connecting…").build();

        let body = gtk::Stack::new();
        body.add_named(&connecting, Some("connecting"));
        body.add_named(&stack, Some("main"));
        body.add_named(&absent, Some("absent"));
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&body));

        let layout = adw::ToolbarView::new();
        layout.add_top_bar(&header);
        let banner = adw::Banner::new("");
        layout.add_top_bar(&banner);
        layout.set_content(Some(&toasts));
        layout.set_hexpand(true);

        let split = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        split.append(&sidebar.widget);
        split.append(&layout);
        window.set_content(Some(&split));

        let this = Rc::new(Window {
            window,
            toasts,
            banner,
            top_bar: Cell::new(TopBar::Unavailable),
            body,
            sidebar,
            stack,
            holders,
            title,
            range_choice,
            awake_button,
            edit_button,
            page: Cell::new(Page::default()),
            range: Cell::new(Range::FiveMinutes),
            overview: OnceCell::new(),
            apps_page: OnceCell::new(),
            procs_page: OnceCell::new(),
            resources: Default::default(),
            startup: OnceCell::new(),
            installed: OnceCell::new(),
            apps_filter: Default::default(),
            stacked: Default::default(),
            narrow: Default::default(),
            home: glib::home_dir().to_string_lossy().into_owned(),
            units: Rc::new(Cell::new(Units::default())),
            accent: theme::Accent::new(),
            glass: Glass::new(),
            daemon: Default::default(),
            admin: Default::default(),
            admin_reading: Default::default(),
            signals: Default::default(),
            data: Default::default(),
            config: Default::default(),
            stop: Default::default(),
            histories: Default::default(),
            hardware: Default::default(),
            preferences: Default::default(),
            scrolled: Default::default(),
            waiting: Default::default(),
            fetching: Default::default(),
            fetch_again: Default::default(),
            updated: Default::default(),
            hardware_fetched: Default::default(),
            hardware_fetching: Default::default(),
            ranged_fetched: Default::default(),
            live_fetched: Default::default(),
            open_preferences: Default::default(),
            unrecorded: Default::default(),
        });
        this.fit_narrow_windows(search_label);
        let config = Config::default();
        this.accent.set(&config.accent);
        this.glass.apply(config.background, config.glass);
        this.add_actions();
        this.watch_widgets();
        this.watch_keys();
        this.build(Page::default());
        this.sidebar.select(Page::default());
        this.render();
        this.start();
        this.watch_top_bar();
        this
    }

    fn fit_narrow_windows(self: &Rc<Self>, search: adw::ButtonContent) {
        let limit = |px: f64| {
            adw::Breakpoint::new(adw::BreakpointCondition::new_length(
                adw::BreakpointConditionLengthType::MaxWidth,
                px,
                adw::LengthUnit::Px,
            ))
        };
        let compact = limit(COMPACT_PX);
        let weak = self.weak();
        compact.connect_apply(move |_| {
            if let Some(this) = weak.upgrade() {
                this.sidebar.set_compact(true);
            }
        });
        let weak = self.weak();
        compact.connect_unapply(move |_| {
            if let Some(this) = weak.upgrade() {
                this.sidebar.set_compact(false);
            }
        });
        // Only one breakpoint applies at a time, so the narrower one does both.
        let narrow = limit(NARROW_PX);
        let ranges = self.range_choice.clone();
        let title = self.title.clone();
        let say = move |names: [&str; 3]| {
            // A narrow header has no room to keep the longest title's width.
            title.set_width_chars(if names[0] == "5 m" { 8 } else { 11 });

            let buttons = std::iter::successors(ranges.first_child(), |b| b.next_sibling());
            for (button, name) in buttons.zip(names) {
                if let Ok(button) = button.downcast::<gtk::ToggleButton>() {
                    button.set_label(name);
                }
            }
        };
        let words = search.label();
        let weak = self.weak();
        let shorten = search.clone();
        let short = say.clone();
        narrow.connect_apply(move |_| {
            shorten.set_label("");
            short(["5 m", "1 h", "12 h"]);
            if let Some(this) = weak.upgrade() {
                this.sidebar.set_compact(true);
                this.set_narrow(true);
            }
        });
        let weak = self.weak();
        narrow.connect_unapply(move |_| {
            search.set_label(&words);
            say(["5 min", "1 hour", "12 hours"]);
            if let Some(this) = weak.upgrade() {
                this.sidebar.set_compact(false);
                this.set_narrow(false);
            }
        });
        self.window.add_breakpoint(compact);
        self.window.add_breakpoint(narrow);
    }

    fn set_narrow(self: &Rc<Self>, narrow: bool) {
        self.narrow.set(narrow);
        if let Some(overview) = self.overview.get() {
            overview.set_narrow(narrow);
        }
        for page in self.resources.iter().filter_map(OnceCell::get) {
            page.set_narrow(narrow);
        }
        if let Some(apps) = self.apps_page.get() {
            apps.set_narrow(narrow);
        }
        if let Some(procs) = self.procs_page.get() {
            procs.set_narrow(narrow);
        }
        self.render();
    }

    pub(in crate::ui) fn hides(&self, column: AppColumn) -> bool {
        let config = self.config.borrow();
        config
            .current()
            .is_some_and(|c| c.hidden_columns.contains(&column))
    }

    /// The Overview's cards that are on screen, in order.
    pub(in crate::ui) fn shown_cards(&self) -> Vec<CardKind> {
        let config = self.config.borrow();
        let hardware = self.hardware.borrow();
        let totals = &self.data.borrow().totals;
        let cards = config
            .current()
            .map_or_else(Card::defaults, |c| c.overview.clone());
        cards
            .into_iter()
            .map(|c| c.kind)
            .filter(|&kind| {
                kind == CardKind::Apps
                    || hardware.lists(Page::of_resource(kind), totals, Page::Overview)
            })
            .collect()
    }

    /// A handle for callbacks that must not keep the window alive.
    pub(in crate::ui) fn weak(self: &Rc<Self>) -> Weak<Window> {
        Rc::downgrade(self)
    }

    /// What runs now, for the search.
    pub(in crate::ui) fn running_apps(&self) -> AppList {
        self.data.borrow().apps.clone()
    }

    pub fn open(self: &Rc<Self>, options: &cli::Options) {
        if let Some(page) = options.page {
            self.show_page(page);
        }
        let first = !self.window.is_visible();
        self.window.present();
        if first {
            // On the sidebar, where the arrows change pages at once.
            self.focus_sidebar();
        }
        if options.preferences {
            // Preferences need the daemon's config, which may still be on its way.
            if self.config.borrow().current().is_some() {
                self.show_preferences();
            } else {
                self.open_preferences.set(true);
            }
        }
    }

    pub(in crate::ui) fn toast(&self, message: &str) {
        self.toasts.add_toast(adw::Toast::new(message));
    }
}
