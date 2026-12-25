//! The Apps table: sortable columns, and a row that opens to show the app's own graphs,
//! facts and processes. The Apps page and the Overview's Apps card are both this.
use super::card::{segmented, Card};
use super::graph::{Graph, Marker};
use super::snapshot::Snapshot;
use super::text::{set_tip, Text};
use super::tile::Tile;
use super::Window;
use crate::format;
use crate::model::apps::{self, AppRow, Filter, Sort, Status};
use crate::model::series;
use crate::stop::Button;
use gtk::glib;
use gtk::prelude::*;
use perch_proto::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

/// The most processes one open row lists.
const PROCESSES: usize = 30;

const COLUMNS: [(AppColumn, Sort, &str, i32); 8] = [
    (AppColumn::Cpu, Sort::Cpu, "CPU", 72),
    (AppColumn::Memory, Sort::Memory, "Memory", 94),
    (AppColumn::Gpu, Sort::Gpu, "GPU", 66),
    (AppColumn::Disk, Sort::Disk, "Disk", 92),
    (AppColumn::Network, Sort::Network, "Network", 100),
    (AppColumn::Status, Sort::Status, "Status", 122),
    (AppColumn::Age, Sort::Age, "Age", 68),
    (AppColumn::Port, Sort::Port, "Port", 62),
];
pub(super) const STOP_WIDTH: i32 = 88;

struct ProcessLine {
    widget: gtk::Box,
    id: ProcId,
    cpu: Text,
    memory: Text,
    stop: gtk::Button,
}

struct Details {
    widget: gtk::Box,
    cpu: Graph,
    memory: Graph,
    facts: gtk::Grid,
    shown_facts: RefCell<Vec<(String, String)>>,
    processes: gtk::Box,
    lines: RefCell<Vec<ProcessLine>>,
}

/// A column heading's title and arrow, after its icon.
pub(super) fn head(button: &gtk::Button, icon: &str) -> gtk::Label {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let image = gtk::Image::from_icon_name(icon);
    image.set_accessible_role(gtk::AccessibleRole::Presentation);
    let label = gtk::Label::new(None);
    content.append(&image);
    content.append(&label);
    button.set_child(Some(&content));
    label
}

fn icon(sort: Sort) -> &'static str {
    match sort {
        Sort::Name => "perch-installed-symbolic",
        Sort::Cpu => "perch-cpu-symbolic",
        Sort::Memory => "perch-memory-symbolic",
        Sort::Gpu => "perch-gpu-symbolic",
        Sort::Disk => "perch-disk-symbolic",
        Sort::Network => "perch-network-symbolic",
        Sort::Status => "object-select-symbolic",
        Sort::Age => "document-open-recent-symbolic",
        Sort::Port => "network-server-symbolic",
    }
}

struct RowView {
    row: gtk::ListBoxRow,
    body: gtk::Box,
    tile: Tile,
    name: gtk::Label,
    port: gtk::Label,
    /// Status is not one of them: its words are in `said`.
    cells: Vec<(AppColumn, Text)>,
    status: gtk::Box,
    said: gtk::Label,
    stop: gtk::Button,
    lock: gtk::Image,
    details: Option<Details>,
}

pub struct AppsTable {
    pub widget: gtk::Box,
    list: gtk::ListBox,
    heads: Vec<(Sort, gtk::Button, gtk::Label)>,
    empty: gtk::Label,
    more: gtk::Button,
    rows: RefCell<HashMap<ProcId, RowView>>,
    order: Rc<RefCell<HashMap<ProcId, usize>>>,
    sort: Cell<(Sort, bool)>,
    query: RefCell<String>,
    open: Cell<Option<ProcId>>,
    /// Rows shown until "Show all" is pressed.
    limit: Option<usize>,
    all: Cell<bool>,
    marker: Marker,
    window: Weak<Window>,
}

fn key(id: ProcId) -> String {
    String::from(id)
}

fn id_of(row: &gtk::ListBoxRow) -> Option<ProcId> {
    ProcId::try_from(row.widget_name().to_string()).ok()
}

impl AppsTable {
    pub fn new(window: Weak<Window>, limit: Option<usize>) -> Rc<AppsTable> {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.add_css_class("glass-table");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        header.add_css_class("glass-head");
        let mut heads = Vec::new();
        let name = gtk::Button::new();
        name.set_hexpand(true);
        let label = head(&name, icon(Sort::Name));
        name.child().inspect(|c| c.set_halign(gtk::Align::Start));
        header.append(&name);
        heads.push((Sort::Name, name, label));
        for (_, sort, _, width) in COLUMNS {
            let button = gtk::Button::new();
            button.set_size_request(width, -1);
            let label = head(&button, icon(sort));
            button.child().inspect(|c| c.set_halign(gtk::Align::Start));
            header.append(&button);
            heads.push((sort, button, label));
        }
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_size_request(STOP_WIDTH, -1);
        header.append(&spacer);
        widget.append(&header);

        let list = gtk::ListBox::new();
        list.add_css_class("glass-rows");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.update_property(&[gtk::accessible::Property::Label("Apps")]);
        widget.append(&list);
        let empty = gtk::Label::builder()
            .label("No app matches this filter.")
            .xalign(0.0)
            .visible(false)
            .build();
        empty.add_css_class("glass-dim");
        empty.add_css_class("glass-empty");
        widget.append(&empty);
        let more = gtk::Button::new();
        more.set_halign(gtk::Align::Start);
        more.add_css_class("flat");
        more.add_css_class("glass-link");
        more.set_visible(false);
        widget.append(&more);

        let order: Rc<RefCell<HashMap<ProcId, usize>>> = Default::default();
        let ranks = order.clone();
        list.set_sort_func(move |a, b| {
            let ranks = ranks.borrow();
            let rank = |r: &gtk::ListBoxRow| id_of(r).and_then(|id| ranks.get(&id).copied());
            rank(a).cmp(&rank(b)).into()
        });
        let table = Rc::new(AppsTable {
            widget,
            list,
            heads,
            empty,
            more,
            rows: Default::default(),
            order,
            sort: Cell::new((Sort::Memory, true)),
            query: Default::default(),
            open: Default::default(),
            limit,
            all: Default::default(),
            marker: Default::default(),
            window,
        });
        table.watch();
        table
    }

    fn redraw_window(&self) {
        if let Some(window) = self.window.upgrade() {
            window.render();
        }
    }

    fn watch(self: &Rc<Self>) {
        for (sort, button, _) in &self.heads {
            let (sort, table) = (*sort, Rc::downgrade(self));
            button.connect_clicked(move |_| {
                if let Some(table) = table.upgrade() {
                    let (now, down) = table.sort.get();
                    // Names start from A, numbers from the largest.
                    let next = if now == sort {
                        (sort, !down)
                    } else {
                        (sort, !matches!(sort, Sort::Name | Sort::Port))
                    };
                    table.sort.set(next);
                    table.redraw_window();
                }
            });
        }
        let table = Rc::downgrade(self);
        self.more.connect_clicked(move |_| {
            if let Some(table) = table.upgrade() {
                table.all.set(!table.all.get());
                table.redraw_window();
            }
        });
        let table = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let (Some(table), Some(id)) = (table.upgrade(), id_of(row)) {
                let open = (table.open.get() != Some(id)).then_some(id);
                table.open.set(open);
                table.redraw_window();
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let table = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(table) = table.upgrade() else {
                return glib::Propagation::Proceed;
            };
            table.key(key, modifiers)
        });
        self.list.add_controller(keys);
    }

    fn focused(&self) -> Option<gtk::Widget> {
        let window = self.window.upgrade()?;
        gtk::prelude::GtkWindowExt::focus(&window.window).filter(|w| w.is_ancestor(&self.list))
    }

    fn focused_row(&self) -> Option<gtk::ListBoxRow> {
        let focus = self.focused()?;
        focus
            .clone()
            .downcast::<gtk::ListBoxRow>()
            .ok()
            .or_else(|| {
                focus
                    .ancestor(gtk::ListBoxRow::static_type())
                    .and_downcast()
            })
    }

    fn key(&self, key: gtk::gdk::Key, modifiers: gtk::gdk::ModifierType) -> glib::Propagation {
        use gtk::gdk::Key;
        let Some(row) = self.focused_row() else {
            return glib::Propagation::Proceed;
        };
        let Some(id) = id_of(&row) else {
            return glib::Propagation::Proceed;
        };
        let plain = !modifiers
            .intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK);
        match key {
            Key::Delete | Key::KP_Delete if plain => {
                // A row that sorted out of view comes back, to show what it asks.
                let around = row.ancestor(gtk::Viewport::static_type());
                if let Some(viewport) = around.and_downcast::<gtk::Viewport>() {
                    viewport.scroll_to(&row, None);
                }
                if let Some(window) = self.window.upgrade() {
                    window.press_stop(Button::App(id));
                }
                glib::Propagation::Stop
            }
            Key::Escape if self.open.get().is_some() => {
                self.open.set(None);
                row.grab_focus();
                self.redraw_window();
                glib::Propagation::Stop
            }
            // Tab goes from a row to its Stop button, and from there out of the list,
            // where by default it would walk through every row.
            Key::Tab if plain && self.open.get() != Some(id) => {
                let rows = self.rows.borrow();
                let stop = rows.get(&id).map(|r| r.stop.clone());
                let on_row = self.focused().is_some_and(|f| f == row);
                match stop.filter(|s| on_row && s.is_visible()) {
                    Some(stop) => {
                        stop.grab_focus();
                    }
                    None => {
                        if let Some(window) = self.window.upgrade() {
                            window.focus_sidebar();
                        }
                    }
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    pub fn set_query(&self, query: &str) {
        self.query.replace(query.to_string());
    }

    /// The `n`th row on screen.
    #[cfg(debug_assertions)]
    pub fn row(&self, n: i32) -> Option<gtk::ListBoxRow> {
        let rows = (0..).map_while(|i| self.list.row_at_index(i));
        rows.filter(|r| r.is_visible()).nth(n as usize)
    }

    /// The rows on screen and the open one, for the tests.
    #[cfg(debug_assertions)]
    pub fn debug(&self) -> (usize, Option<ProcId>) {
        let rows = (0..).map_while(|i| self.list.row_at_index(i));
        (rows.filter(|r| r.is_visible()).count(), self.open.get())
    }

    /// Whether a row is open, with graphs of its own.
    pub fn has_open(&self) -> bool {
        self.open.get().is_some()
    }

    /// The keyboard goes to the first row on screen.
    pub fn focus_first(&self) {
        let mut i = 0;
        while let Some(row) = self.list.row_at_index(i) {
            if row.is_visible() {
                row.grab_focus();
                return;
            }
            i += 1;
        }
    }

    /// Opens one app's row and puts the keyboard on it.
    pub fn show(&self, id: ProcId) {
        self.open.set(Some(id));
        self.all.set(true);
        self.query.replace(String::new());
        self.redraw_window();
        if let Some(view) = self.rows.borrow().get(&id) {
            view.row.grab_focus();
        }
    }

    /// Unused and longest idle first.
    pub fn sort_by_status(&self) {
        self.sort.set((Sort::Status, true));
    }

    pub fn update(&self, data: &Snapshot, filter: Filter) {
        let shown_column = |c: AppColumn| !data.config.hidden_columns.contains(&c);
        let (sort, down) = self.sort.get();
        for (at, button, label) in &self.heads {
            let title = COLUMNS.iter().find(|c| c.1 == *at).map_or("Name", |c| c.2);
            let arrow = match (*at == sort, down) {
                (false, _) => "",
                (true, true) => " ↓",
                (true, false) => " ↑",
            };
            set_text(label, &format!("{title}{arrow}"));
            if let Some((column, ..)) = COLUMNS.iter().find(|c| c.1 == *at) {
                button.set_visible(shown_column(*column));
            }
        }

        let query = self.query.borrow().clone();
        let mut listed: Vec<(&App, AppRow)> = data
            .apps
            .apps
            .iter()
            .filter(|a| apps::matches(a, &query))
            .filter_map(|a| apps::row(a).map(|r| (a, r)))
            .filter(|(_, r)| filter.takes(r.protected.is_some()))
            .collect();
        listed.sort_by(|a, b| {
            let order = apps::compare(&a.1, &b.1, sort);
            if down {
                order.reverse()
            } else {
                order
            }
        });
        let total = listed.len();
        let limit = self.limit.filter(|_| !self.all.get());
        listed.truncate(limit.unwrap_or(total));
        self.empty.set_visible(listed.is_empty());
        let over = self.limit.is_some_and(|l| total > l);
        self.more.set_visible(over);
        if over {
            let text = if self.all.get() {
                "Show fewer".to_string()
            } else {
                format!("Show all {total} apps")
            };
            self.more.set_label(&text);
        }

        // A row that goes takes the keyboard with it, so it moves to the same place.
        let focused = self.focused_row().map(|r| (id_of(&r), r.index()));
        let running: HashSet<ProcId> = data
            .apps
            .apps
            .iter()
            .filter_map(|a| a.processes.first().map(|p| p.id))
            .collect();
        let moved;
        {
            let mut rows = self.rows.borrow_mut();
            rows.retain(|id, view| {
                let keep = running.contains(id);
                if !keep {
                    self.list.remove(&view.row);
                }
                keep
            });
            let order = listed.iter().enumerate();
            let order: HashMap<_, _> = order.map(|(i, (_, r))| (r.id, i)).collect();
            moved = *self.order.borrow() != order;
            self.order.replace(order);
            for (app, row) in &listed {
                let view = rows.entry(row.id).or_insert_with(|| {
                    let view = row_view(row.id, self.window.clone());
                    self.list.append(&view.row);
                    view
                });
                fill_row(view, app, row, data);
                self.fill_details(view, app, row, data);
            }
            let order = self.order.borrow();
            for (id, view) in rows.iter() {
                view.row.set_visible(order.contains_key(id));
            }
        }
        // Sorting lays every row out again.
        if moved {
            self.list.invalidate_sort();
        }
        if let Some((Some(id), place)) = focused {
            if !running.contains(&id) {
                let next = self.list.row_at_index(place);
                match next.filter(|r| r.is_visible()) {
                    Some(row) => {
                        row.grab_focus();
                    }
                    None => self.focus_first(),
                }
            }
        }
    }

    fn fill_details(&self, view: &mut RowView, app: &App, row: &AppRow, data: &Snapshot) {
        if self.open.get() != Some(row.id) {
            if let Some(details) = view.details.take() {
                view.body.remove(&details.widget);
            }
            return;
        }
        let details = view.details.get_or_insert_with(|| {
            let details = details_view(&self.marker);
            view.body.append(&details.widget);
            details
        });
        for (graph, kind) in [
            (&details.cpu, CardKind::Cpu),
            (&details.memory, CardKind::Memory),
        ] {
            let chart = data
                .history
                .and_then(|h| series::app_chart(h, row.id, kind));
            graph.set(chart, data.units, data.no_history());
        }
        let root = &app.processes[0];
        let mut facts = vec![(
            "Last used".to_string(),
            app.idle_for
                .map_or_else(|| "Now".to_string(), |s| format!("{} ago", apps::age(s))),
        )];
        facts.push(("Processes".to_string(), app.processes.len().to_string()));
        if let Some(cwd) = &root.cwd {
            facts.push(("Folder".to_string(), format::folder(cwd, data.home)));
        }
        facts.push(("Command".to_string(), root.command.clone()));
        facts.push(("User".to_string(), root.user.clone()));
        if !app.ports.is_empty() {
            let ports: Vec<String> = app.ports.iter().map(u16::to_string).collect();
            facts.push(("Ports".to_string(), ports.join(", ")));
        }
        if let Some(why) = row.status.why() {
            facts.push(("Unused".to_string(), why.to_string()));
        }
        if let Some(why) = &app.protected {
            facts.push(("Cannot be stopped".to_string(), why.clone()));
        }
        if *details.shown_facts.borrow() != facts {
            fill_facts(&details.facts, &facts);
            details.shown_facts.replace(facts);
        }
        fill_processes(details, app, data, &self.window);
    }

    pub fn redraw(&self) {
        for view in self.rows.borrow().values() {
            if let Some(details) = &view.details {
                details.cpu.widget.redraw();
                details.memory.widget.redraw();
            }
        }
    }
}

fn row_view(id: ProcId, window: Weak<Window>) -> RowView {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.add_css_class("glass-line");
    let names = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    names.set_hexpand(true);
    let tile = Tile::new();
    let name = gtk::Label::builder()
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .width_chars(12)
        .build();
    name.add_css_class("strong");
    let port = gtk::Label::new(None);
    port.add_css_class("glass-dim");
    names.append(&tile.widget);
    names.append(&name);
    names.append(&port);
    line.append(&names);
    // Status is a pill, only as wide as its words, in a column as wide as the rest.
    let status = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    status.add_css_class("glass-status");
    status.set_halign(gtk::Align::Start);
    status.set_valign(gtk::Align::Center);
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("dot");
    dot.set_valign(gtk::Align::Center);
    status.append(&dot);
    let said = gtk::Label::new(None);
    let cells = COLUMNS
        .iter()
        .filter_map(|&(column, _, _, width)| {
            if column == AppColumn::Status {
                status.append(&said);
                let holder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                holder.set_size_request(width, -1);
                holder.append(&status);
                line.append(&holder);
                None
            } else {
                let cell = Text::new(width);
                line.append(&cell);
                Some((column, cell))
            }
        })
        .collect();
    let end = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    end.set_size_request(STOP_WIDTH, -1);
    // Or its button's would pass up, and the names would not line up.
    end.set_hexpand(false);
    let stop = gtk::Button::with_label("Stop");
    stop.add_css_class("glass-stop");
    stop.set_hexpand(true);
    stop.set_halign(gtk::Align::End);
    stop.set_valign(gtk::Align::Center);
    stop.connect_clicked(move |_| {
        if let Some(window) = window.upgrade() {
            window.press_stop(Button::App(id));
        }
    });
    let lock = gtk::Image::from_icon_name("system-lock-screen-symbolic");
    lock.set_hexpand(true);
    lock.set_halign(gtk::Align::End);
    lock.set_margin_end(14);
    lock.add_css_class("glass-dim");
    end.append(&stop);
    end.append(&lock);
    line.append(&end);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&line);
    let row = gtk::ListBoxRow::builder()
        .child(&body)
        .selectable(false)
        .activatable(true)
        .build();
    row.set_widget_name(&key(id));
    RowView {
        row,
        body,
        tile,
        name,
        port,
        cells,
        status,
        said,
        stop,
        lock,
        details: None,
    }
}

pub(super) fn set_text(label: &gtk::Label, text: &str) {
    if label.text() != text {
        label.set_text(text);
    }
}

/// "Stop", "Sure?" or "Stopping…", in the matching colour.
pub(super) fn dress(stop: &gtk::Button, armed: bool, stopping: bool, name: &str) {
    let text = if stopping {
        "Stopping…"
    } else if armed {
        "Sure?"
    } else {
        "Stop"
    };
    if stop.label().as_deref() != Some(text) {
        stop.set_label(text);
    }
    if armed {
        stop.add_css_class("armed");
    } else {
        stop.remove_css_class("armed");
    }
    let said = if armed {
        format!("Press again to stop {name}")
    } else {
        format!("{text} {name}")
    };
    stop.update_property(&[gtk::accessible::Property::Label(&said)]);
}

fn fill_row(view: &RowView, app: &App, row: &AppRow, data: &Snapshot) {
    view.tile.set(&row.name);
    set_text(&view.name, &row.name);
    let hidden = &data.config.hidden_columns;
    let port = row
        .ports
        .first()
        .filter(|_| hidden.contains(&AppColumn::Port))
        .map_or_else(String::new, |p| format!(":{p}"));
    set_text(&view.port, &port);
    let rate = |v: Option<f64>| {
        v.map_or_else(format::dash, |v| {
            format::rate_cell(v, data.units.rate, data.units.decimals)
        })
    };
    let class = status_class(row.status);
    if !view.status.has_css_class(class) {
        view.status.set_css_classes(&["glass-status", class]);
    }
    let status = !hidden.contains(&AppColumn::Status);
    view.status.parent().inspect(|p| p.set_visible(status));
    set_text(&view.said, &row.status.label());
    set_tip(&view.status, row.status.why());
    for (column, cell) in &view.cells {
        cell.set_visible(!hidden.contains(column));
        let text = match column {
            AppColumn::Cpu => series::percent(row.cpu),
            AppColumn::Memory => format::bytes(row.memory),
            AppColumn::Gpu => row.gpu.map_or_else(format::dash, series::percent),
            AppColumn::Disk => rate(row.disk),
            AppColumn::Network => rate(row.network),
            AppColumn::Status => row.status.label(),
            AppColumn::Age => apps::age(row.age),
            AppColumn::Port => {
                let ports: Vec<String> = row.ports.iter().map(u16::to_string).collect();
                ports.join(", ")
            }
        };
        cell.set(&text);
    }
    let protected = app.protected.is_some();
    view.stop.set_visible(!protected);
    view.lock.set_visible(protected);
    let why = app
        .protected
        .as_ref()
        .map(|why| format!("Cannot be stopped: {why}"));
    set_tip(&view.lock, why.as_deref());
    let armed = data.armed == Some(Button::App(row.id));
    let stopping = app.processes.iter().any(|p| data.stopping.contains(&p.id));
    dress(&view.stop, armed, stopping, &row.name);
    let said = format!(
        "{}, {} of memory, {} CPU, {}",
        row.name,
        format::bytes(row.memory),
        series::percent(row.cpu),
        row.status.label()
    );
    view.row
        .update_property(&[gtk::accessible::Property::Label(&said)]);
}

fn status_class(status: Status) -> &'static str {
    match status {
        Status::InUse => "in-use",
        Status::Idle(_) => "idle",
        Status::Unused(_) => "unused",
        Status::System => "system",
    }
}

fn details_view(marker: &Marker) -> Details {
    let widget = gtk::Box::new(gtk::Orientation::Vertical, 8);
    widget.add_css_class("glass-details");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 22);
    top.set_homogeneous(true);
    let graph = |title: &str| {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let name = gtk::Label::builder().label(title).xalign(0.0).build();
        name.add_css_class("strong");
        let graph = Graph::new(marker, 104, title);
        column.append(&name);
        column.append(&graph.widget);
        top.append(&column);
        graph
    };
    let cpu = graph("CPU");
    let memory = graph("Memory");
    let facts = gtk::Grid::new();
    facts.set_column_homogeneous(true);
    facts.set_valign(gtk::Align::Start);
    top.append(&facts);
    let processes = gtk::Box::new(gtk::Orientation::Vertical, 0);
    widget.append(&top);
    widget.append(&processes);
    Details {
        widget,
        cpu,
        memory,
        facts,
        shown_facts: Default::default(),
        processes,
        lines: Default::default(),
    }
}

fn fill_facts(grid: &gtk::Grid, facts: &[(String, String)]) {
    while let Some(child) = grid.first_child() {
        grid.remove(&child);
    }
    for (i, (name, value)) in facts.iter().enumerate() {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        line.add_css_class("glass-fact");
        let label = gtk::Label::builder().label(name).xalign(0.0).build();
        label.add_css_class("glass-dim");
        let text = gtk::Label::builder()
            .label(value)
            .xalign(1.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(1)
            .tooltip_text(value)
            .build();
        if name == "Command" {
            text.add_css_class("monospace");
        }
        line.append(&label);
        line.append(&text);
        grid.attach(&line, 0, i as i32, 1, 1);
    }
}

fn fill_processes(details: &Details, app: &App, data: &Snapshot, window: &Weak<Window>) {
    let mut processes: Vec<&Process> = app.processes.iter().collect();
    if processes.len() < 2 {
        processes.clear();
    }
    processes.sort_by_key(|p| (std::cmp::Reverse(p.rss + p.swap), p.id));
    processes.truncate(PROCESSES);
    // Lines keep their order while the same processes run, so that none moves under the
    // pointer or the keyboard.
    let same = {
        let lines = details.lines.borrow();
        lines.len() == processes.len()
            && lines.iter().all(|l| processes.iter().any(|p| p.id == l.id))
    };
    if !same {
        while let Some(child) = details.processes.first_child() {
            details.processes.remove(&child);
        }
        let lines = processes
            .iter()
            .map(|p| {
                let line = process_line(p, app.protected.is_none(), window.clone());
                details.processes.append(&line.widget);
                line
            })
            .collect();
        details.lines.replace(lines);
    }
    for line in details.lines.borrow().iter() {
        let Some(p) = processes.iter().find(|p| p.id == line.id) else {
            continue;
        };
        line.cpu.set(&series::percent(p.cpu));
        line.memory.set(&format::bytes(p.rss + p.swap));
        let armed = data.armed == Some(Button::Process(p.id));
        dress(&line.stop, armed, data.stopping.contains(&p.id), &p.name);
    }
}

fn process_line(p: &Process, stoppable: bool, window: Weak<Window>) -> ProcessLine {
    let widget = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    widget.add_css_class("glass-process");
    let name = gtk::Label::builder()
        .label(&p.name)
        .xalign(0.0)
        .width_chars(16)
        .max_width_chars(16)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let command = gtk::Label::builder()
        .label(&p.command)
        .xalign(0.0)
        .hexpand(true)
        .max_width_chars(1)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .tooltip_text(&p.command)
        .build();
    command.add_css_class("glass-dim");
    let pid = Text::new(70);
    pid.set(&format!("PID {}", p.id.pid));
    pid.add_css_class("glass-dim");
    let cpu = Text::new(66);
    let memory = Text::new(82);
    widget.append(&name);
    widget.append(&command);
    for cell in [&pid, &cpu, &memory] {
        widget.append(cell);
    }
    let stop = gtk::Button::with_label("Stop");
    stop.add_css_class("glass-stop");
    stop.set_size_request(STOP_WIDTH, -1);
    stop.set_visible(stoppable);
    let id = p.id;
    stop.connect_clicked(move |_| {
        if let Some(window) = window.upgrade() {
            window.press_stop(Button::Process(id));
        }
    });
    widget.append(&stop);
    ProcessLine {
        widget,
        id,
        cpu,
        memory,
        stop,
    }
}

/// The card around the table, with its filters.
pub struct AppsCard {
    pub card: Card,
    pub table: Rc<AppsTable>,
    pub search: gtk::SearchEntry,
    columns: Vec<(AppColumn, gtk::CheckButton)>,
}

impl AppsCard {
    pub fn new(window: Weak<Window>, limit: Option<usize>) -> AppsCard {
        let card = Card::new("Apps");
        card.tools.append(&segmented(
            "win.apps-filter",
            &[("all", "All"), ("mine", "My apps"), ("system", "System")],
            "Which apps",
        ));
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Filter apps")
            .width_chars(12)
            .max_width_chars(16)
            .build();
        search.update_property(&[gtk::accessible::Property::Label("Filter apps")]);
        card.tools.append(&search);

        let choices = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let columns: Vec<(AppColumn, gtk::CheckButton)> = COLUMNS
            .iter()
            .map(|&(column, _, title, _)| {
                let check = gtk::CheckButton::with_label(title);
                let window = window.clone();
                check.connect_toggled(move |check| {
                    let Some(window) = window.upgrade() else {
                        return;
                    };
                    let hide = !check.is_active();
                    if window.hides(column) != hide {
                        window.edit_config(|c| {
                            c.hidden_columns.retain(|&h| h != column);
                            if hide {
                                c.hidden_columns.push(column);
                            }
                        });
                    }
                });
                choices.append(&check);
                (column, check)
            })
            .collect();
        let popover = gtk::Popover::builder().child(&choices).build();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        content.append(&gtk::Image::from_icon_name("view-list-symbolic"));
        content.append(&gtk::Label::new(Some("Columns")));
        let button = gtk::MenuButton::builder()
            .child(&content)
            .popover(&popover)
            .build();
        button.set_tooltip_text(Some("Choose columns"));
        button.update_property(&[gtk::accessible::Property::Label("Columns")]);
        button.add_css_class("glass-btn");
        card.tools.append(&button);

        let table = AppsTable::new(window.clone(), limit);
        // Its columns have fixed widths, so a narrow window scrolls them sideways.
        let sideways = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&table.widget)
            .build();
        card.append(&sideways);

        let weak = Rc::downgrade(&table);
        let redraw = window.clone();
        search.connect_search_changed(move |search| {
            if let (Some(table), Some(window)) = (weak.upgrade(), redraw.upgrade()) {
                table.set_query(&search.text());
                window.render();
            }
        });
        // Enter, Down and Escape leave the field for what it found.
        let weak = Rc::downgrade(&table);
        search.connect_activate(move |_| {
            if let Some(table) = weak.upgrade() {
                table.focus_first();
            }
        });
        let weak = Rc::downgrade(&table);
        let redraw = window.clone();
        search.connect_stop_search(move |search| {
            search.set_text("");
            if let (Some(table), Some(window)) = (weak.upgrade(), redraw.upgrade()) {
                table.set_query("");
                window.render();
                table.focus_first();
            }
        });
        let down = gtk::EventControllerKey::new();
        down.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&table);
        down.connect_key_pressed(move |_, key, _, _| {
            if !matches!(key, gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down) {
                return glib::Propagation::Proceed;
            }
            if let Some(table) = weak.upgrade() {
                table.focus_first();
            }
            glib::Propagation::Stop
        });
        search.add_controller(down);
        AppsCard {
            card,
            table,
            search,
            columns,
        }
    }

    /// The page's header already says "Apps", so a narrow one leaves the room to the
    /// filters.
    pub fn set_narrow(&self, narrow: bool) {
        self.card.title.set_visible(!narrow);
    }

    pub fn update(&self, data: &Snapshot, filter: Filter) {
        for (column, check) in &self.columns {
            let shown = !data.config.hidden_columns.contains(column);
            if check.is_active() != shown {
                check.set_active(shown);
            }
        }
        let running = data.apps.apps.len();
        let unused = apps::unused(data.apps).0.len();
        let sub = if self.table.limit.is_some() {
            "Select an app for its own graphs.".to_string()
        } else if unused > 0 {
            format!("{running} running. {unused} unused.")
        } else {
            format!("{running} running.")
        };
        self.card.set_sub(&sub);
        self.table.update(data, filter);
    }
}
