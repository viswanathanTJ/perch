//! One part of the machine: its graph, each app's share of it, and its details, all on
//! one screen.
use super::card::{segmented, Card};
use super::graph::{Graph, Marker};
use super::legend::Legend;
use super::panel_view::PanelView;
use super::snapshot::Snapshot;
use super::spark::Spark;
use super::tile::Tile;
use super::Window;
use crate::model::palette::{app_ink, Ink};
use crate::model::series::{self, percent};
use crate::model::{apps, panels, words, Page};
use gtk::prelude::*;
use perch_proto::{CardKind, ProcId};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const APP_TILES: usize = 8;
/// How many apps the stacked graph names before "Everything else".
const STACKED: usize = 6;

struct AppTile {
    button: gtk::Button,
    letter: Tile,
    name: gtk::Label,
    count: gtk::Label,
    value: gtk::Label,
    spark: Spark,
    app: Rc<Cell<Option<ProcId>>>,
}

struct Threads {
    card: Card,
    aside: gtk::Label,
    grid: gtk::Grid,
    cells: RefCell<Vec<(gtk::Label, Spark)>>,
    /// How many graphs stand in a row now.
    across: Cell<usize>,
    narrow: Cell<bool>,
}

pub struct ResourcePage {
    pub widget: gtk::ScrolledWindow,
    kind: CardKind,
    top: gtk::Box,
    low: gtk::Box,
    main: Card,
    graph: Graph,
    legend: Legend,
    by: Card,
    views: gtk::Stack,
    tiles: Vec<AppTile>,
    stacked: Graph,
    stacked_legend: Legend,
    panels: [PanelView; 2],
    threads: Option<Threads>,
}

fn title(kind: CardKind) -> (&'static str, &'static str) {
    let title = Page::of_resource(kind).title();
    match kind {
        CardKind::Temperature => (title, "Apps making the most heat"),
        CardKind::Battery => (title, "Apps using the most power"),
        CardKind::Cpu => (title, "CPU by app"),
        CardKind::Memory => (title, "Memory by app"),
        CardKind::Gpu => (title, "GPU by app"),
        CardKind::Disk => (title, "Disk by app"),
        CardKind::Network | CardKind::Apps => (title, "Network by app"),
    }
}

impl ResourcePage {
    pub fn new(kind: CardKind, window: Weak<Window>) -> ResourcePage {
        let (name, by_name) = title(kind);
        let marker = Marker::default();
        let main = Card::new(name);
        let graph = Graph::new(&marker, 84, name);
        let legend = Legend::new();
        main.append(&graph.widget);
        main.append(&legend.widget);

        let by = Card::new(by_name);
        by.tools.append(&segmented(
            "win.apps-view",
            &[("each", "Each app"), ("stacked", "Stacked")],
            "App graphs",
        ));
        let grid = gtk::Grid::builder()
            .column_spacing(14)
            .row_spacing(2)
            .column_homogeneous(true)
            .row_homogeneous(true)
            .vexpand(true)
            .build();
        let tiles: Vec<AppTile> = (0..APP_TILES).map(|_| app_tile(window.clone())).collect();
        for (i, tile) in tiles.iter().enumerate() {
            let i = i as i32;
            grid.attach(&tile.button, i % 2, i / 2, 1, 1);
        }
        let stacked_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let stacked = Graph::new(&marker, 84, by_name);
        let stacked_legend = Legend::new();
        stacked_box.append(&stacked.widget);
        stacked_box.append(&stacked_legend.widget);
        let views = gtk::Stack::builder().vexpand(true).build();
        views.add_named(&grid, Some("each"));
        views.add_named(&stacked_box, Some("stacked"));
        by.append(&views);

        let top = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        top.set_homogeneous(true);
        top.set_vexpand(true);
        top.append(&main.widget);
        top.append(&by.widget);
        let low = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        low.set_homogeneous(true);
        low.set_size_request(-1, 210);

        let panels = [PanelView::new(), PanelView::new()];
        let threads = (kind == CardKind::Cpu).then(|| {
            let card = Card::new("Each thread");
            let aside = gtk::Label::builder()
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            aside.add_css_class("glass-dim");
            card.tools.append(&aside);
            let grid = gtk::Grid::builder()
                .column_spacing(20)
                .row_spacing(6)
                .column_homogeneous(true)
                .vexpand(true)
                .build();
            card.append(&grid);
            low.append(&card.widget);
            card.widget.set_hexpand(true);
            Threads {
                card,
                aside,
                grid,
                cells: Default::default(),
                across: Default::default(),
                narrow: Default::default(),
            }
        });
        if threads.is_none() {
            for panel in &panels {
                panel.card.widget.set_hexpand(true);
                low.append(&panel.card.widget);
            }
        }

        let body = gtk::Box::new(gtk::Orientation::Vertical, 14);
        body.add_css_class("glass-page");
        body.append(&top);
        body.append(&low);
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&body)
            .build();
        ResourcePage {
            widget,
            kind,
            top,
            low,
            main,
            graph,
            legend,
            by,
            views,
            tiles,
            stacked,
            stacked_legend,
            panels,
            threads,
        }
    }

    /// Cards one above the other in a narrow window.
    pub fn set_narrow(&self, narrow: bool) {
        let orientation = if narrow {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        };
        for row in [&self.top, &self.low] {
            row.set_orientation(orientation);
            row.set_homogeneous(!narrow);
        }
        if let Some(threads) = &self.threads {
            threads.narrow.set(narrow);
        }
    }

    pub fn update(&self, data: &Snapshot) {
        let kind = self.kind;
        let history = data.history;
        let hardware = data.hardware.get();
        let chart = history.and_then(|h| series::total(kind, h, data.totals.mem_total));
        let sentence = match kind {
            CardKind::Cpu => words::cpu(data.totals, history, super::graph::utc_offset()),
            CardKind::Memory => words::memory(data.totals, &data.config.limits),
            CardKind::Gpu => words::gpu(hardware),
            CardKind::Disk => words::disk(data.totals),
            CardKind::Network => words::network(&data.totals.health),
            CardKind::Temperature => words::temperature(data.totals, hardware),
            CardKind::Battery => words::battery(hardware, data.totals.battery),
            CardKind::Apps => String::new(),
        };
        self.main.set_sub(&sentence);
        self.graph.describe(&sentence);
        self.legend.set(chart.as_ref(), data.units, true);
        let empty = match kind {
            CardKind::Gpu if history.is_some() => "This driver does not say how busy it is",
            _ => data.no_history(),
        };
        self.graph.set(chart, data.units, empty);
        self.update_apps(data);
        match &self.threads {
            Some(threads) => update_threads(threads, data),
            None => self.update_panels(data),
        }
    }

    fn update_apps(&self, data: &Snapshot) {
        let kind = self.kind;
        let mut rows = apps::rows(data.apps);
        let value = |r: &apps::AppRow| words::app_value(r, kind, data.units).0;
        rows.retain(|r| value(r) > 0.0);
        rows.sort_by(|a, b| {
            value(b)
                .total_cmp(&value(a))
                .then_with(|| a.name.cmp(&b.name))
        });
        let leader = words::leader(rows.first().map(|r| {
            let text = words::app_value(r, kind, data.units).1;
            (r.name.as_str(), text)
        }));
        let sub = match kind {
            CardKind::Battery => {
                "Judged by CPU use, because computers do not report power for each app.".to_string()
            }
            CardKind::Temperature => "Judged by CPU use, the main source of heat.".to_string(),
            _ => leader,
        };
        self.by.set_sub(&sub);
        let view = if data.stacked { "stacked" } else { "each" };
        self.views.set_visible_child_name(view);
        if data.stacked {
            let chart = data
                .history
                .map(|h| series::by_app(kind, h, STACKED))
                .filter(|c| !c.lines.is_empty());
            self.stacked_legend.set(chart.as_ref(), data.units, false);
            self.stacked.set(chart, data.units, data.no_history());
            return;
        }
        rows.truncate(APP_TILES);
        // One scale for every tile, so that their heights compare.
        let history_of = |id: ProcId| {
            let app = data.history?.apps.iter().find(|a| a.id == id)?;
            Some(series::of_app(app, kind))
        };
        let peak = rows
            .iter()
            .filter_map(|r| history_of(r.id))
            .flat_map(|s| s.iter().flatten())
            .fold(0.0_f32, |m, &v| m.max(v));
        for (i, tile) in self.tiles.iter().enumerate() {
            let Some(row) = rows.get(i) else {
                // Still takes its place, so that the others keep their size.
                tile.button.set_child_visible(false);
                tile.app.set(None);
                continue;
            };
            tile.button.set_child_visible(true);
            tile.app.set(Some(row.id));
            tile.letter.set(&row.name);
            tile.name.set_text(&row.name);
            tile.count.set_text(&row.processes.to_string());
            let text = words::app_value(row, kind, data.units).1;
            tile.value.set_text(&text);
            let processes = if row.processes == 1 {
                "process"
            } else {
                "processes"
            };
            tile.button.set_tooltip_text(Some(&format!(
                "{} {processes}, running for {}. Opens in Apps",
                row.processes,
                apps::age(row.age)
            )));
            tile.button
                .update_property(&[gtk::accessible::Property::Label(&format!(
                    "{}, {text}. Show in Apps",
                    row.name
                ))]);
            let values = history_of(row.id).map_or(&[][..], |s| &s[..]);
            tile.spark.set(values, app_ink(&row.name), peak * 1.05);
        }
    }

    fn update_panels(&self, data: &Snapshot) {
        let sources = panels::Sources {
            totals: data.totals,
            hardware: data.hardware.get(),
            history: data.history,
            admin: data.admin,
        };
        let panels = panels::panels(self.kind, &sources);
        for (i, view) in self.panels.iter().enumerate() {
            view.card.widget.set_visible(i < panels.len());
            if let Some(panel) = panels.get(i) {
                view.set(panel);
            }
        }
        // An older service tells no details at all.
        if panels.is_empty() {
            let view = &self.panels[0];
            view.card.widget.set_visible(true);
            view.set(&panels::Panel {
                title: "Details",
                sub: "Restart Perch’s service to see them: systemctl --user restart perchd"
                    .to_string(),
                ..Default::default()
            });
        }
    }

    pub fn redraw(&self) {
        self.graph.widget.redraw();
        self.stacked.widget.redraw();
        for tile in &self.tiles {
            tile.spark.redraw();
        }
        if let Some(threads) = &self.threads {
            for (_, spark) in threads.cells.borrow().iter() {
                spark.redraw();
            }
        }
    }
}

fn app_tile(window: Weak<Window>) -> AppTile {
    let grid = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(2)
        .build();
    let letter = Tile::new();
    let name = gtk::Label::builder()
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    name.add_css_class("strong");
    let count = gtk::Label::builder().xalign(0.0).hexpand(true).build();
    count.add_css_class("glass-dim");
    count.add_css_class("caption");
    let value = gtk::Label::new(None);
    value.add_css_class("strong");
    value.add_css_class("numeric");
    let spark = Spark::new(14);
    spark.widget.set_vexpand(true);
    grid.attach(&letter.widget, 0, 0, 1, 1);
    grid.attach(&name, 1, 0, 1, 1);
    grid.attach(&count, 2, 0, 1, 1);
    grid.attach(&value, 3, 0, 1, 1);
    grid.attach(&spark.widget, 0, 1, 4, 1);
    let button = gtk::Button::builder().child(&grid).build();
    button.add_css_class("glass-app");
    let app: Rc<Cell<Option<ProcId>>> = Default::default();
    let chosen = app.clone();
    button.connect_clicked(move |_| {
        if let (Some(window), Some(id)) = (window.upgrade(), chosen.get()) {
            window.show_app(id);
        }
    });
    AppTile {
        button,
        letter,
        name,
        count,
        value,
        spark,
        app,
    }
}

/// How many graphs stand in a row, so that any processor fits.
fn across(threads: usize) -> usize {
    match threads {
        0..=4 => threads.max(1),
        5..=8 => 4,
        9..=12 => 6,
        13..=32 => 8,
        _ => 16,
    }
}

fn update_threads(threads: &Threads, data: &Snapshot) {
    let cpu = data.hardware.get().map(|h| &h.cpu);
    let recorded = data.history.map_or(0, |h| h.threads.len());
    let count = cpu.map_or(recorded, |c| c.per_thread.len().max(recorded));
    let narrow = threads.narrow.get();
    let across = if narrow {
        across(count).min(4)
    } else {
        across(count)
    };
    if threads.cells.borrow().len() != count || threads.across.replace(across) != across {
        threads.across.set(across);
        while let Some(child) = threads.grid.first_child() {
            threads.grid.remove(&child);
        }
        let cells = (0..count)
            .map(|i| {
                let cell = gtk::Box::new(gtk::Orientation::Vertical, 2);
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                let name = gtk::Label::builder()
                    .label(match across {
                        16 => format!("{}", i + 1),
                        _ => format!("Thread {}", i + 1),
                    })
                    .xalign(0.0)
                    .hexpand(true)
                    .build();
                name.add_css_class("glass-dim");
                name.add_css_class("caption");
                let value = gtk::Label::new(None);
                value.add_css_class("caption");
                value.add_css_class("strong");
                value.add_css_class("numeric");
                line.append(&name);
                line.append(&value);
                let spark = Spark::new(if count > across * 2 { 14 } else { 26 });
                spark.widget.set_vexpand(true);
                cell.append(&line);
                cell.append(&spark.widget);
                threads
                    .grid
                    .attach(&cell, (i % across) as i32, (i / across) as i32, 1, 1);
                (value, spark)
            })
            .collect();
        threads.cells.replace(cells);
    }
    let mut busiest: Option<(usize, f64)> = None;
    for (i, (value, spark)) in threads.cells.borrow().iter().enumerate() {
        let series = data.history.and_then(|h| h.threads.get(i));
        let now = cpu
            .and_then(|c| c.per_thread.get(i).copied())
            .or_else(|| series?.iter().rev().find_map(|v| v.map(f64::from)));
        if let Some(now) = now {
            if busiest.is_none_or(|b| now > b.1) {
                busiest = Some((i, now));
            }
        }
        value.set_text(&now.map_or_else(String::new, percent));
        let values = series.map_or(&[][..], |s| &s[..]);
        spark.set(values, Ink::Cpu, 100.0);
    }
    threads
        .card
        .set_sub(&busiest.map_or_else(String::new, |(i, v)| {
            format!("Thread {} is the busiest, {}.", i + 1, percent(v))
        }));
    let mut parts = Vec::new();
    // First, where a narrow card cannot cut it off.
    if let Some(watts) = data.admin.and_then(|a| a.cpu_watts) {
        parts.push(format!("{watts:.1} W"));
    }
    if let Some(cpu) = cpu {
        parts.extend(cpu.model.clone());
        if let Some(mhz) = cpu.mhz {
            let max = cpu
                .max_mhz
                .map_or_else(String::new, |m| format!(" of {:.1}", m / 1000.0));
            parts.push(format!("{:.1}{max} GHz", mhz / 1000.0));
        }
        if let Some(cache) = cpu.l3_cache {
            parts.push(format!("{} cache", crate::format::bytes(cache)));
        }
    }
    threads.aside.set_text(&parts.join(", "));
}
