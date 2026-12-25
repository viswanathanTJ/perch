//! The first page: how the machine is doing in plain words, and a card per part that the
//! user arranges.
use super::apps::AppsCard;
use super::card::Card;
use super::graph::{self, Graph, Marker};
use super::legend::Legend;
use super::snapshot::Snapshot;
use super::Window;
use crate::format;
use crate::model::apps::{self, Filter};
use crate::model::series::{self, percent};
use crate::model::{layout, words, Page};
use gtk::prelude::*;
use perch_proto::{Card as Placed, CardKind, HealthGrade};
use std::cell::{Cell, RefCell};
use std::rc::Weak;

/// The graph cards' height, from the design.
const CARD_HEIGHT: i32 = 286;
/// How many apps a graph split by app names before "Everything else".
const BY_APP: usize = 6;

const ALL: [CardKind; 8] = [
    CardKind::Cpu,
    CardKind::Memory,
    CardKind::Gpu,
    CardKind::Disk,
    CardKind::Network,
    CardKind::Temperature,
    CardKind::Battery,
    CardKind::Apps,
];

fn name(kind: CardKind) -> &'static str {
    Page::of_resource(kind).title()
}

/// The buttons a card gets while the page is being rearranged.
struct Edit {
    row: gtk::Box,
    back: gtk::Button,
    on: gtk::Button,
    width: gtk::Button,
}

struct GraphView {
    card: Card,
    split: gtk::Box,
    total: gtk::ToggleButton,
    by_app: gtk::ToggleButton,
    graph: Graph,
    legend: Legend,
    edit: Edit,
}

struct AppsView {
    apps: AppsCard,
    edit: Edit,
}

enum View {
    Graph(Box<GraphView>),
    Apps(Box<AppsView>),
}

impl View {
    fn widget(&self) -> &gtk::Box {
        match self {
            View::Graph(view) => &view.card.widget,
            View::Apps(view) => &view.apps.card.widget,
        }
    }

    fn edit(&self) -> &Edit {
        match self {
            View::Graph(view) => &view.edit,
            View::Apps(view) => &view.edit,
        }
    }
}

struct Status {
    widget: gtk::Box,
    badge: gtk::Image,
    title: gtk::Label,
    text: gtk::Label,
    top: gtk::Box,
    specs: gtk::Grid,
    shown_specs: RefCell<(Vec<(&'static str, String)>, bool)>,
    note: gtk::Box,
    count: gtk::Label,
    unused: gtk::Label,
}

pub struct Overview {
    pub widget: gtk::ScrolledWindow,
    status: Status,
    grid: gtk::Grid,
    add: Card,
    choices: gtk::FlowBox,
    cards: RefCell<Vec<(CardKind, View)>>,
    /// What the grid holds now: each card and its width, and the number of columns.
    laid: RefCell<(Vec<(CardKind, u8)>, usize)>,
    offered: RefCell<Vec<CardKind>>,
    narrow: Cell<bool>,
    marker: Marker,
    window: Weak<Window>,
}

impl Overview {
    pub fn new(window: Weak<Window>) -> Overview {
        let status = status_card();
        let grid = gtk::Grid::builder()
            .column_spacing(14)
            .row_spacing(14)
            .column_homogeneous(true)
            .build();
        let add = Card::new("Add a card");
        let reset = gtk::Button::with_label("Put everything back");
        reset.add_css_class("glass-btn");
        let weak = window.clone();
        reset.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.edit_config(|c| c.overview = Placed::defaults());
            }
        });
        add.tools.append(&reset);
        let choices = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .halign(gtk::Align::Start)
            .min_children_per_line(2)
            .max_children_per_line(8)
            .column_spacing(8)
            .row_spacing(8)
            .build();
        add.append(&choices);

        let body = gtk::Box::new(gtk::Orientation::Vertical, 14);
        body.add_css_class("glass-page");
        body.append(&status.widget);
        body.append(&grid);
        body.append(&add.widget);
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&body)
            .build();
        Overview {
            widget,
            status,
            grid,
            add,
            choices,
            cards: Default::default(),
            laid: Default::default(),
            offered: Default::default(),
            narrow: Default::default(),
            marker: Default::default(),
            window,
        }
    }

    pub fn set_narrow(&self, narrow: bool) {
        self.narrow.set(narrow);
        // The facts go under the verdict when there is no room beside it.
        let orientation = if narrow {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        };
        self.status.top.set_orientation(orientation);
        let align = if narrow {
            gtk::Align::Start
        } else {
            gtk::Align::End
        };
        self.status.specs.set_halign(align);
    }

    pub fn update(&self, data: &Snapshot, filter: Filter) {
        self.update_status(data);
        let listed = |kind: CardKind| {
            kind == CardKind::Apps
                || data
                    .hardware
                    .lists(Page::of_resource(kind), data.totals, Page::Overview)
        };
        let placed: Vec<Placed> = data
            .config
            .overview
            .iter()
            .filter(|c| listed(c.kind))
            .cloned()
            .collect();
        self.arrange(&placed);
        let cards = self.cards.borrow();
        for (i, card) in placed.iter().enumerate() {
            let Some((_, view)) = cards.iter().find(|c| c.0 == card.kind) else {
                continue;
            };
            let edit = view.edit();
            edit.row.set_visible(data.editing);
            edit.back.set_sensitive(i > 0);
            edit.on.set_sensitive(i + 1 < placed.len());
            let wider = if card.width > 1 { "narrow" } else { "wide" };
            edit.width
                .update_property(&[gtk::accessible::Property::Label(&format!(
                    "Make {} {wider}",
                    name(card.kind)
                ))]);
            let widget = view.widget();
            if data.editing {
                widget.add_css_class("editing");
            } else {
                widget.remove_css_class("editing");
            }
            match view {
                View::Graph(view) => {
                    // The move and size buttons take its place while editing.
                    view.split.set_visible(splits(card.kind) && !data.editing);
                    update_graph(view, card, data)
                }
                View::Apps(view) => view.apps.update(data, filter),
            }
        }

        self.add.widget.set_visible(data.editing);
        let offered: Vec<CardKind> = ALL
            .into_iter()
            .filter(|&k| listed(k) && !data.config.overview.iter().any(|c| c.kind == k))
            .collect();
        if *self.offered.borrow() != offered || self.choices.first_child().is_none() {
            self.offer(&offered);
        }
    }

    fn offer(&self, kinds: &[CardKind]) {
        while let Some(child) = self.choices.first_child() {
            self.choices.remove(&child);
        }
        for &kind in kinds {
            let button = gtk::Button::with_label(&format!("+ {}", name(kind)));
            button.add_css_class("glass-btn");
            let window = self.window.clone();
            button.connect_clicked(move |_| {
                if let Some(window) = window.upgrade() {
                    window.edit_config(|c| c.overview.push(Placed::new(kind)));
                }
            });
            self.choices.insert(&button, -1);
        }
        if kinds.is_empty() {
            let label = gtk::Label::new(Some("Every card is showing."));
            label.add_css_class("glass-dim");
            self.choices.insert(&label, -1);
        }
        self.offered.replace(kinds.to_vec());
    }

    /// Puts the cards in the grid, keeping their widgets and the keyboard's place.
    fn arrange(&self, placed: &[Placed]) {
        let columns = if self.narrow.get() { 1 } else { 2 };
        let wanted: Vec<(CardKind, u8)> = placed.iter().map(|c| (c.kind, c.width)).collect();
        if *self.laid.borrow() == (wanted.clone(), columns) {
            return;
        }
        let focus = self
            .window
            .upgrade()
            .and_then(|w| gtk::prelude::GtkWindowExt::focus(&w.window));
        while let Some(child) = self.grid.first_child() {
            self.grid.remove(&child);
        }
        let mut cards = self.cards.borrow_mut();
        let widths: Vec<u8> = placed.iter().map(|c| c.width).collect();
        for (card, (column, row, width)) in placed.iter().zip(layout::place(&widths, columns)) {
            if !cards.iter().any(|c| c.0 == card.kind) {
                let view = if card.kind == CardKind::Apps {
                    View::Apps(Box::new(self.apps_view()))
                } else {
                    View::Graph(Box::new(self.graph_view(card.kind)))
                };
                cards.push((card.kind, view));
            }
            if let Some((_, view)) = cards.iter().find(|c| c.0 == card.kind) {
                self.grid.attach(view.widget(), column, row, width, 1);
            }
        }
        self.laid.replace((wanted, columns));
        drop(cards);
        if let Some(focus) = focus.filter(|f| f.root().is_some()) {
            focus.grab_focus();
        }
    }

    fn edit_row(&self, kind: CardKind) -> Edit {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        row.set_visible(false);
        let button = |icon: &str, label: String| {
            let button = gtk::Button::from_icon_name(icon);
            button.add_css_class("flat");
            button.set_tooltip_text(Some(&label));
            button.update_property(&[gtk::accessible::Property::Label(&label)]);
            row.append(&button);
            button
        };
        let back = button("go-previous-symbolic", format!("Move {} back", name(kind)));
        let on = button("go-next-symbolic", format!("Move {} on", name(kind)));
        let width = button(
            "object-flip-horizontal-symbolic",
            format!("Make {} wide", name(kind)),
        );
        let hide = button("window-close-symbolic", format!("Hide {}", name(kind)));
        for (button, step) in [(&back, -1), (&on, 1)] {
            let window = self.window.clone();
            button.connect_clicked(move |_| {
                if let Some(window) = window.upgrade() {
                    let shown = window.shown_cards();
                    window.edit_config(|c| layout::shift(&mut c.overview, kind, step, &shown));
                }
            });
        }
        let window = self.window.clone();
        width.connect_clicked(move |_| {
            if let Some(window) = window.upgrade() {
                window.edit_config(|c| {
                    if let Some(card) = c.overview.iter_mut().find(|c| c.kind == kind) {
                        card.width = 3 - card.width.clamp(1, 2);
                    }
                });
            }
        });
        let window = self.window.clone();
        hide.connect_clicked(move |_| {
            if let Some(window) = window.upgrade() {
                window.edit_config(|c| c.overview.retain(|c| c.kind != kind));
            }
        });
        Edit {
            row,
            back,
            on,
            width,
        }
    }

    fn apps_view(&self) -> AppsView {
        let apps = AppsCard::new(self.window.clone(), Some(8));
        let edit = self.edit_row(CardKind::Apps);
        apps.card.tools.append(&edit.row);
        AppsView { apps, edit }
    }

    fn graph_view(&self, kind: CardKind) -> GraphView {
        let card = Card::new(name(kind));
        card.widget.set_size_request(-1, CARD_HEIGHT);
        // The title opens the part's own page.
        let open = gtk::Button::new();
        open.add_css_class("glass-open");
        let inside = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        card.heading.remove(&card.title);
        inside.append(&card.title);
        let arrow = gtk::Image::from_icon_name("go-next-symbolic");
        arrow.add_css_class("glass-dim");
        inside.append(&arrow);
        open.set_child(Some(&inside));
        open.set_tooltip_text(Some(&format!("Open {}", name(kind))));
        open.update_property(&[gtk::accessible::Property::Label(&format!(
            "Open {}",
            name(kind)
        ))]);
        let window = self.window.clone();
        open.connect_clicked(move |_| {
            if let Some(window) = window.upgrade() {
                window.go_to(Page::of_resource(kind));
            }
        });
        card.heading.append(&open);

        let split = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        split.add_css_class("glass-seg");
        split.update_property(&[gtk::accessible::Property::Label(&format!(
            "{} view",
            name(kind)
        ))]);
        let total = gtk::ToggleButton::with_label("Total");
        let by_app = gtk::ToggleButton::with_label("By app");
        by_app.set_group(Some(&total));
        for (button, on) in [(&total, false), (&by_app, true)] {
            split.append(button);
            let window = self.window.clone();
            button.connect_clicked(move |_| {
                if let Some(window) = window.upgrade() {
                    window.edit_config(|c| {
                        if let Some(card) = c.overview.iter_mut().find(|c| c.kind == kind) {
                            card.by_app = on;
                        }
                    });
                }
            });
        }
        split.set_visible(splits(kind));
        card.tools.append(&split);
        let edit = self.edit_row(kind);
        card.tools.append(&edit.row);

        let graph = Graph::new(&self.marker, 84, name(kind));
        let legend = Legend::new();
        card.append(&graph.widget);
        card.append(&legend.widget);
        GraphView {
            card,
            split,
            total,
            by_app,
            graph,
            legend,
            edit,
        }
    }

    fn update_status(&self, data: &Snapshot) {
        let status = &self.status;
        let hardware = data.hardware.get();
        let (good, title, text) = words::verdict(data.totals, hardware, &data.config.limits);
        set_text(&status.title, title);
        set_text(&status.text, &text);
        if good {
            status.badge.remove_css_class("bad");
            status.badge.set_icon_name(Some("perch-overview-symbolic"));
        } else {
            status.badge.add_css_class("bad");
            status.badge.set_icon_name(Some("dialog-warning-symbolic"));
        }
        let specs = (specs(data), self.narrow.get());
        if *status.shown_specs.borrow() != specs {
            while let Some(child) = status.specs.first_child() {
                status.specs.remove(&child);
            }
            // Two to a line leaves room for a processor's name and the battery's figures.
            let across = 2;
            for (i, (icon, text)) in (0..).zip(&specs.0) {
                let item = gtk::Box::new(gtk::Orientation::Horizontal, 7);
                let image = gtk::Image::from_icon_name(icon);
                image.add_css_class("glass-dim");
                image.set_accessible_role(gtk::AccessibleRole::Presentation);
                let label = gtk::Label::builder()
                    .label(text)
                    .xalign(0.0)
                    .tooltip_text(text)
                    .build();
                // A long one, such as a processor's name, may be cut short.
                let long = text.chars().count();
                if long > 18 {
                    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    label.set_width_chars(if specs.1 { 18 } else { long.min(32) as i32 });
                }
                item.append(&image);
                item.append(&label);
                status.specs.attach(&item, i % across, i / across, 1, 1);
            }
            status.shown_specs.replace(specs);
        }
        let (names, bytes) = apps::unused(data.apps);
        status.note.set_visible(!names.is_empty());
        if !names.is_empty() {
            let count = match names.len() {
                1 => "1 app is".to_string(),
                n => format!("{n} apps are"),
            };
            let holds = if names.len() == 1 { "holds" } else { "hold" };
            set_text(&status.count, &format!("{count} running but unused."));
            let held = format::bytes(bytes);
            set_text(
                &status.unused,
                &format!("{} {holds} {held}.", names.join(", ")),
            );
        }
    }

    pub fn redraw(&self) {
        for (_, view) in self.cards.borrow().iter() {
            match view {
                View::Graph(view) => view.graph.widget.redraw(),
                View::Apps(view) => view.apps.table.redraw(),
            }
        }
    }
}

fn set_text(label: &gtk::Label, text: &str) {
    if label.text() != text {
        label.set_text(text);
    }
}

/// Temperature and battery belong to no one app.
fn splits(kind: CardKind) -> bool {
    !matches!(kind, CardKind::Temperature | CardKind::Battery)
}

fn update_graph(view: &GraphView, card: &Placed, data: &Snapshot) {
    let kind = card.kind;
    let by_app = card.by_app && splits(kind);
    let choice = if by_app { &view.by_app } else { &view.total };
    if !choice.is_active() {
        choice.set_active(true);
    }
    let history = data.history;
    let hardware = data.hardware.get();
    let chart = history.and_then(|h| match by_app {
        true => Some(series::by_app(kind, h, BY_APP)).filter(|c| !c.lines.is_empty()),
        false => series::total(kind, h, data.totals.mem_total),
    });
    let sentence = if by_app {
        let top = apps::rows(data.apps)
            .into_iter()
            .map(|r| {
                let (value, text) = words::app_value(&r, kind, data.units);
                (value, r.name, text)
            })
            .filter(|(value, ..)| *value > 0.0)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        words::leader(
            top.as_ref()
                .map(|(_, name, text)| (name.as_str(), text.clone())),
        )
    } else {
        match kind {
            CardKind::Cpu => words::cpu(data.totals, history, graph::utc_offset()),
            CardKind::Memory => words::memory(data.totals, &data.config.limits),
            CardKind::Gpu => words::gpu(hardware),
            CardKind::Disk => words::disk(data.totals),
            CardKind::Network => words::network(&data.totals.health),
            CardKind::Temperature => words::temperature(data.totals, hardware),
            CardKind::Battery => words::battery(hardware, data.totals.battery),
            CardKind::Apps => String::new(),
        }
    };
    view.card.set_sub(&sentence);
    view.graph.describe(&sentence);
    view.legend.set(chart.as_ref(), data.units, !by_app);
    let empty = match kind {
        CardKind::Gpu if history.is_some() => "This driver does not say how busy it is",
        _ => data.no_history(),
    };
    view.graph.set(chart, data.units, empty);
}

/// The facts in the corner of the status card, each only if the machine says it.
fn specs(data: &Snapshot) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let hardware = data.hardware.get();
    if let Some(h) = hardware {
        if !h.system.os.is_empty() {
            out.push(("computer-symbolic", h.system.os.clone()));
        }
        if let Some(model) = &h.cpu.model {
            let text = format!("{model}, {} threads", h.cpu.threads);
            out.push(("perch-cpu-symbolic", text));
        }
    }
    if data.totals.mem_total > 0 {
        let memory = format::bytes(data.totals.mem_total);
        out.push(("perch-memory-symbolic", memory));
    }
    if let Some(h) = hardware.filter(|h| h.system.uptime > 0) {
        let up = format!("On for {}", apps::age(h.system.uptime));
        out.push(("document-open-recent-symbolic", up));
    }
    let health = &data.totals.health;
    if health.grade != HealthGrade::Unknown {
        let link = if health.wifi.is_some() {
            "Wi-Fi"
        } else {
            "Online"
        };
        let text = health
            .latency_ms
            .map_or_else(|| "Offline".to_string(), |ms| format!("{link}, {ms:.0} ms"));
        out.push(("perch-network-symbolic", text));
    }
    if let Some(level) = data.totals.battery {
        let mut text = percent(level.charge_pct.round()).replace(".0%", "%");
        if let Some(battery) = hardware.and_then(|h| h.batteries.first()) {
            if let Some(left) = battery.seconds_left {
                let until = if level.charging { "to full" } else { "left" };
                text.push_str(&format!(", about {} {until}", format::duration(left)));
            }
            if let Some(health) = battery.health_pct {
                text.push_str(&format!(", health {health:.0}%"));
            }
        }
        out.push(("perch-battery-symbolic", text));
    }
    out
}

fn status_card() -> Status {
    let widget = gtk::Box::new(gtk::Orientation::Vertical, 12);
    widget.add_css_class("glass-card");
    widget.set_accessible_role(gtk::AccessibleRole::Group);
    widget.update_property(&[gtk::accessible::Property::Label(
        "How the computer is doing",
    )]);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    let badge = gtk::Image::from_icon_name("perch-overview-symbolic");
    badge.add_css_class("glass-badge");
    badge.set_pixel_size(24);
    badge.set_valign(gtk::Align::Center);
    badge.set_accessible_role(gtk::AccessibleRole::Presentation);
    top.append(&badge);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_valign(gtk::Align::Center);
    let title = gtk::Label::builder().xalign(0.0).build();
    title.add_css_class("glass-verdict");
    let text = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .max_width_chars(58)
        .build();
    text.add_css_class("glass-dim");
    words.append(&title);
    words.append(&text);
    top.append(&words);
    let specs = gtk::Grid::builder()
        .column_spacing(18)
        .row_spacing(5)
        .hexpand(true)
        .halign(gtk::Align::End)
        .valign(gtk::Align::Center)
        .build();
    top.append(&specs);
    widget.append(&top);

    let note = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    note.add_css_class("glass-note");
    let count = gtk::Label::new(None);
    count.add_css_class("glass-warn");
    let unused = gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .build();
    let review = gtk::Button::with_label("Review");
    review.add_css_class("glass-btn");
    review.set_valign(gtk::Align::Center);
    review.set_action_name(Some("win.review"));
    note.append(&count);
    note.append(&unused);
    note.append(&review);
    note.set_visible(false);
    widget.append(&note);
    Status {
        widget,
        badge,
        title,
        text,
        top,
        specs,
        shown_specs: Default::default(),
        note,
        count,
        unused,
    }
}
