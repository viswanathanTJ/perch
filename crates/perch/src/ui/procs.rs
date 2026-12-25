//! The Processes page: every process by itself, in a list that only builds the rows on
//! screen.
use super::apps::{dress, head, set_text, STOP_WIDTH};
use super::card::{segmented, Card};
use super::snapshot::Snapshot;
use super::text::{set_tip, Text};
use super::tile::Tile;
use super::Window;
use crate::format;
use crate::model::apps::{age, Filter};
use crate::model::procs::{self, ProcRow, ProcSort};
use crate::model::series::percent;
use crate::stop::Button;
use gtk::prelude::*;
use gtk::{gio, glib};
use perch_proto::{AppColumn, ProcId};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

const COLUMNS: [(ProcSort, &str, &str, i32); 9] = [
    (ProcSort::Name, "Name", "perch-processes-symbolic", 144),
    (ProcSort::Pid, "PID", "view-list-symbolic", 58),
    (ProcSort::App, "App", "perch-installed-symbolic", 156),
    (ProcSort::Cpu, "CPU", "perch-cpu-symbolic", 66),
    (ProcSort::Memory, "Memory", "perch-memory-symbolic", 88),
    (ProcSort::Gpu, "GPU", "perch-gpu-symbolic", 60),
    (ProcSort::Disk, "Disk", "perch-disk-symbolic", 90),
    (ProcSort::Network, "Network", "perch-network-symbolic", 98),
    (ProcSort::Age, "Age", "document-open-recent-symbolic", 64),
];
/// Long enough for the list to finish laying its rows out again.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(60);
/// Past this many rows leaving together, the list is filled afresh.
const AT_ONCE: usize = 20;
const CLOSES: &str = "Stops this process only. That can close its whole app.";

type Facts = Vec<(&'static str, String)>;

/// What the rows are drawn from, as of the last refresh.
#[derive(Default)]
struct Shown {
    rows: HashMap<ProcId, ProcRow>,
    armed: Option<Button>,
    stopping: HashSet<ProcId>,
    units: format::Units,
    home: String,
    gpu: bool,
}

/// The widgets of one row, used again for whichever process scrolls into it.
struct Line {
    widget: gtk::Box,
    id: Rc<Cell<Option<ProcId>>>,
    name: Text,
    pid: Text,
    tile: Tile,
    app: Text,
    cpu: Text,
    memory: Text,
    gpu: Text,
    disk: Text,
    network: Text,
    age: Text,
    stop: gtk::Button,
    lock: gtk::Image,
    /// What the open row says, and the widget that says it.
    facts: RefCell<Option<(Facts, gtk::Grid)>>,
}

pub struct ProcsPage {
    pub widget: gtk::Box,
    pub search: gtk::SearchEntry,
    card: Card,
    list: gtk::ListView,
    scroll: gtk::ScrolledWindow,
    heads: Vec<(ProcSort, gtk::Button, gtk::Label)>,
    empty: gtk::Label,
    /// One item per listed process, the same one for as long as it is listed.
    store: gio::ListStore,
    items: RefCell<HashMap<ProcId, glib::BoxedAnyObject>>,
    sorted: gtk::SortListModel,
    sorter: gtk::CustomSorter,
    lines: RefCell<Vec<(glib::WeakRef<gtk::ListItem>, Rc<Line>)>>,
    shown: Rc<RefCell<Shown>>,
    sort: Rc<Cell<(ProcSort, bool)>>,
    query: RefCell<String>,
    open: Cell<Option<ProcId>>,
    window: Weak<Window>,
    #[cfg(debug_assertions)]
    took: Cell<std::time::Duration>,
}

fn id_of(item: &glib::Object) -> Option<ProcId> {
    let boxed = item.downcast_ref::<glib::BoxedAnyObject>()?;
    Some(*boxed.borrow::<ProcId>())
}

impl ProcsPage {
    pub fn new(window: Weak<Window>) -> Rc<ProcsPage> {
        let card = Card::new("Processes");
        card.widget.set_vexpand(true);
        card.tools.append(&segmented(
            "win.apps-filter",
            &[("all", "All"), ("mine", "My apps"), ("system", "System")],
            "Which processes",
        ));
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Name, PID or app")
            .width_chars(14)
            .max_width_chars(20)
            .build();
        search.update_property(&[gtk::accessible::Property::Label("Filter processes")]);
        card.tools.append(&search);

        let table = gtk::Box::new(gtk::Orientation::Vertical, 0);
        table.add_css_class("glass-table");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        header.add_css_class("glass-head");
        let heads: Vec<(ProcSort, gtk::Button, gtk::Label)> = COLUMNS
            .iter()
            .map(|&(sort, _, icon, width)| {
                let button = gtk::Button::new();
                button.set_size_request(width, -1);
                button.set_hexpand(sort == ProcSort::Name);
                let label = head(&button, icon);
                button.child().inspect(|c| c.set_halign(gtk::Align::Start));
                header.append(&button);
                (sort, button, label)
            })
            .collect();
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_size_request(STOP_WIDTH, -1);
        header.append(&spacer);
        table.append(&header);

        let shown: Rc<RefCell<Shown>> = Default::default();
        let sort = Rc::new(Cell::new((ProcSort::Memory, true)));
        let sorter = {
            let (shown, sort) = (shown.clone(), sort.clone());
            gtk::CustomSorter::new(move |a, b| {
                let shown = shown.borrow();
                let row = |o: &glib::Object| id_of(o).and_then(|id| shown.rows.get(&id));
                let (Some(a), Some(b)) = (row(a), row(b)) else {
                    return gtk::Ordering::Equal;
                };
                let (by, down) = sort.get();
                let order = procs::compare(a, b, by);
                if down {
                    order.reverse().into()
                } else {
                    order.into()
                }
            })
        };
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let sorted = gtk::SortListModel::new(Some(store.clone()), Some(sorter.clone()));
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::new(
            Some(gtk::NoSelection::new(Some(sorted.clone()))),
            Some(factory.clone()),
        );
        list.add_css_class("glass-rows");
        list.set_single_click_activate(true);
        // Shift+Tab leaves too, rather than walking back through every row.
        list.set_tab_behavior(gtk::ListTabBehavior::Item);
        list.update_property(&[gtk::accessible::Property::Label("Processes")]);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        table.append(&scroll);
        let empty = gtk::Label::builder()
            .label("No process matches this filter.")
            .xalign(0.0)
            .visible(false)
            .build();
        empty.add_css_class("glass-dim");
        empty.add_css_class("glass-empty");
        table.append(&empty);
        // Its columns have fixed widths, so a narrow window scrolls them sideways.
        let sideways = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&table)
            .build();
        card.append(&sideways);
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.add_css_class("glass-page");
        widget.append(&card.widget);

        let page = Rc::new(ProcsPage {
            widget,
            search,
            card,
            list,
            scroll,
            heads,
            empty,
            store,
            items: Default::default(),
            sorted,
            sorter,
            lines: Default::default(),
            shown,
            sort,
            query: Default::default(),
            open: Default::default(),
            window,
            #[cfg(debug_assertions)]
            took: Default::default(),
        });
        page.build_rows(&factory);
        page.watch();
        page
    }

    fn build_rows(self: &Rc<Self>, factory: &gtk::SignalListItemFactory) {
        let weak = Rc::downgrade(self);
        factory.connect_setup(move |_, item| {
            let (Some(page), Some(item)) = (weak.upgrade(), item.downcast_ref::<gtk::ListItem>())
            else {
                return;
            };
            let line = Rc::new(line(page.window.clone()));
            item.set_child(Some(&line.widget));
            page.lines.borrow_mut().push((item.downgrade(), line));
        });
        let weak = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let (Some(page), Some(item)) = (weak.upgrade(), item.downcast_ref::<gtk::ListItem>())
            else {
                return;
            };
            if let Some(line) = page.line_of(item) {
                page.fill(item, &line);
            }
        });
        let weak = Rc::downgrade(self);
        factory.connect_unbind(move |_, item| {
            let (Some(page), Some(item)) = (weak.upgrade(), item.downcast_ref::<gtk::ListItem>())
            else {
                return;
            };
            // A spare row answers to no process.
            if let Some(line) = page.line_of(item) {
                line.id.set(None);
            }
        });
        let weak = Rc::downgrade(self);
        factory.connect_teardown(move |_, item| {
            if let Some(page) = weak.upgrade() {
                page.lines
                    .borrow_mut()
                    .retain(|(i, _)| i.upgrade().is_some_and(|i| &i != item));
            }
        });
    }

    fn line_of(&self, item: &gtk::ListItem) -> Option<Rc<Line>> {
        let lines = self.lines.borrow();
        let found = lines
            .iter()
            .find(|(i, _)| i.upgrade().is_some_and(|i| i == *item));
        found.map(|(_, line)| line.clone())
    }

    fn line_for(&self, id: ProcId) -> Option<Rc<Line>> {
        let lines = self.lines.borrow();
        let found = lines.iter().find(|(_, line)| line.id.get() == Some(id));
        found.map(|(_, line)| line.clone())
    }

    /// Brings a row into view once it has grown.
    fn reveal(self: &Rc<Self>, id: ProcId) {
        let page = Rc::downgrade(self);
        glib::timeout_add_local_once(SETTLE, move || {
            let Some(page) = page.upgrade() else { return };
            if let Some(position) = page.position(id) {
                page.list
                    .scroll_to(position, gtk::ListScrollFlags::NONE, None);
            }
        });
    }

    fn redraw_window(&self) {
        if let Some(window) = self.window.upgrade() {
            window.render();
        }
    }

    fn watch(self: &Rc<Self>) {
        for (sort, button, _) in &self.heads {
            let (sort, page) = (*sort, Rc::downgrade(self));
            button.connect_clicked(move |_| {
                if let Some(page) = page.upgrade() {
                    let (now, down) = page.sort.get();
                    // Words start from A, numbers from the largest.
                    let next = if now == sort {
                        (sort, !down)
                    } else {
                        let words = matches!(sort, ProcSort::Name | ProcSort::Pid | ProcSort::App);
                        (sort, !words)
                    };
                    page.sort.set(next);
                    page.redraw_window();
                }
            });
        }
        let page = Rc::downgrade(self);
        self.scroll.vadjustment().connect_value_changed(move |_| {
            if let Some(window) = page.upgrade().and_then(|p| p.window.upgrade()) {
                window.scrolling();
            }
        });
        let page = Rc::downgrade(self);
        self.list.connect_activate(move |_, position| {
            let Some(page) = page.upgrade() else { return };
            if let Some(id) = page.sorted.item(position).as_ref().and_then(id_of) {
                page.open.set((page.open.get() != Some(id)).then_some(id));
                page.redraw_window();
                page.reveal(id);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let page = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            use gtk::gdk::Key;
            let Some(page) = page.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let Some((id, on_stop)) = page.focused() else {
                return glib::Propagation::Proceed;
            };
            let plain = !modifiers.intersects(gtk::gdk::ModifierType::CONTROL_MASK);
            match key {
                Key::Delete | Key::KP_Delete if plain => {
                    // A row that sorted out of view comes back, to show what it asks.
                    if let Some(position) = page.position(id) {
                        page.list
                            .scroll_to(position, gtk::ListScrollFlags::NONE, None);
                    }
                    if let Some(window) = page.window.upgrade() {
                        window.press_stop(Button::Process(id));
                    }
                    glib::Propagation::Stop
                }
                Key::Escape if page.open.get().is_some() => {
                    page.open.set(None);
                    page.redraw_window();
                    glib::Propagation::Stop
                }
                // From a row to its Stop button, and from there out of the list.
                Key::Tab if plain && !modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK) => {
                    let line = page.line_for(id);
                    let stop = line.map(|l| l.stop.clone()).filter(|s| s.is_visible());
                    match stop.filter(|_| !on_stop) {
                        Some(stop) => {
                            stop.grab_focus();
                        }
                        None => {
                            if let Some(window) = page.window.upgrade() {
                                window.focus_sidebar();
                            }
                        }
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.list.add_controller(keys);

        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |search| {
            if let Some(page) = weak.upgrade() {
                page.query.replace(search.text().to_string());
                page.redraw_window();
            }
        });
        // Enter, Down and Escape leave the field for what it found.
        let weak = Rc::downgrade(self);
        self.search.connect_activate(move |_| {
            if let Some(page) = weak.upgrade() {
                page.focus_first();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_stop_search(move |search| {
            search.set_text("");
            if let Some(page) = weak.upgrade() {
                page.query.replace(String::new());
                page.redraw_window();
                page.focus_first();
            }
        });
        let down = gtk::EventControllerKey::new();
        down.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        down.connect_key_pressed(move |_, key, _, _| {
            if !matches!(key, gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down) {
                return glib::Propagation::Proceed;
            }
            if let Some(page) = weak.upgrade() {
                page.focus_first();
            }
            glib::Propagation::Stop
        });
        self.search.add_controller(down);
    }

    /// The process the keyboard is on, and whether it is on that row's Stop button.
    pub(super) fn focused(&self) -> Option<(ProcId, bool)> {
        let window = self.window.upgrade()?;
        let focus = gtk::prelude::GtkWindowExt::focus(&window.window)?;
        if !focus.is_ancestor(&self.list) {
            return None;
        }
        let lines = self.lines.borrow();
        let (_, line) = lines.iter().find(|(_, line)| {
            focus.first_child().as_ref() == Some(line.widget.upcast_ref())
                || focus.is_ancestor(&line.widget)
        })?;
        Some((line.id.get()?, focus == line.stop))
    }

    fn position(&self, id: ProcId) -> Option<u32> {
        (0..self.sorted.n_items())
            .find(|&i| self.sorted.item(i).as_ref().and_then(id_of) == Some(id))
    }

    pub fn focus_first(&self) {
        if self.sorted.n_items() > 0 {
            let flags = gtk::ListScrollFlags::FOCUS;
            self.list.scroll_to(0, flags, None);
            self.list.grab_focus();
        }
    }

    /// Opens one process's row and puts the keyboard on it. `false` when it is not listed.
    pub fn show(self: &Rc<Self>, id: ProcId) -> bool {
        self.search.set_text("");
        self.query.replace(String::new());
        self.open.set(Some(id));
        self.redraw_window();
        let Some(position) = self.position(id) else {
            return false;
        };
        self.list
            .scroll_to(position, gtk::ListScrollFlags::FOCUS, None);
        self.list.grab_focus();
        self.reveal(id);
        true
    }

    pub fn set_narrow(&self, narrow: bool) {
        self.card.title.set_visible(!narrow);
    }

    pub fn update(&self, data: &Snapshot, filter: Filter) {
        #[cfg(debug_assertions)]
        let start = std::time::Instant::now();
        let gpu = !data.config.hidden_columns.contains(&AppColumn::Gpu);
        let (sort, down) = self.sort.get();
        for (at, button, label) in &self.heads {
            let title = COLUMNS.iter().find(|c| c.0 == *at).map_or("", |c| c.1);
            let arrow = match (*at == sort, down) {
                (false, _) => "",
                (true, true) => " ↓",
                (true, false) => " ↑",
            };
            set_text(label, &format!("{title}{arrow}"));
            button.set_visible(*at != ProcSort::Gpu || gpu);
        }

        let query = self.query.borrow().clone();
        let listed: Vec<ProcRow> = procs::rows(data.apps)
            .into_iter()
            .filter(|r| filter.takes(r.protected.is_some()) && procs::matches(r, &query))
            .collect();
        let focused = self.focused();
        let place = focused.and_then(|(id, _)| self.position(id));
        let offset = self.scroll.vadjustment().value();

        {
            let mut shown = self.shown.borrow_mut();
            shown.armed = data.armed;
            shown.stopping = data.stopping.clone();
            shown.units = data.units;
            shown.home = data.home.to_string();
            shown.gpu = gpu;
            shown.rows = listed.iter().map(|r| (r.id, r.clone())).collect();
        }
        let moved = self.reconcile(&listed);
        for (item, line) in self.lines.borrow().clone_lines() {
            if item.item().is_some() {
                self.fill(&item, &line);
            }
        }
        self.empty.set_visible(listed.is_empty());
        let sub = format!(
            "{} running in {} apps. Stopping one process can close its whole app.",
            procs::count(data.apps),
            data.apps.apps.len()
        );
        self.card.set_sub(&sub);

        if moved {
            self.keep_place(focused, place, offset);
        }
        #[cfg(debug_assertions)]
        self.took.set(start.elapsed());
    }

    /// Takes out what went and puts in what came, then sorts again only if the order no
    /// longer holds. Whether any row moved.
    fn reconcile(&self, listed: &[ProcRow]) -> bool {
        let mut items = self.items.borrow_mut();
        let keep: HashSet<ProcId> = listed.iter().map(|r| r.id).collect();
        let mut moved = false;
        let gone: Vec<u32> = (0..self.store.n_items())
            .filter(|&i| {
                let item = self.store.item(i);
                let id = item.as_ref().and_then(id_of);
                id.is_none_or(|id| !keep.contains(&id))
            })
            .collect();
        if gone.len() > AT_ONCE {
            // A new filter: one change, not hundreds.
            let kept: Vec<glib::Object> = (0..self.store.n_items())
                .filter(|i| gone.binary_search(i).is_err())
                .filter_map(|i| self.store.item(i))
                .collect();
            self.store.splice(0, self.store.n_items(), &kept);
            moved = true;
        } else {
            // From the end, so that the places still to go stay where they are.
            for &i in gone.iter().rev() {
                self.store.remove(i);
                moved = true;
            }
        }
        items.retain(|id, _| keep.contains(id));
        let mut added = Vec::new();
        for row in listed {
            if let Entry::Vacant(free) = items.entry(row.id) {
                added.push(free.insert(glib::BoxedAnyObject::new(row.id)).clone());
            }
        }
        if !added.is_empty() {
            self.store.extend_from_slice(&added);
            moved = true;
        }
        let out_of_order = (1..self.sorted.n_items()).any(|i| {
            let pair = self.sorted.item(i - 1).zip(self.sorted.item(i));
            pair.is_some_and(|(a, b)| self.sorter.compare(&a, &b) == gtk::Ordering::Larger)
        });
        if out_of_order {
            self.sorter.changed(gtk::SorterChange::Different);
            moved = true;
        }
        moved
    }

    /// GTK follows one row when the list changes, moving the view with it. The view goes
    /// back where it was, and the keyboard stays on the same process, or on its place.
    fn keep_place(&self, focused: Option<(ProcId, bool)>, place: Option<u32>, offset: f64) {
        let mut on_stop = None;
        if let Some((id, stop)) = focused {
            let last = self.sorted.n_items().checked_sub(1);
            let position = self
                .position(id)
                .or_else(|| place.zip(last).map(|(p, last)| p.min(last)));
            if let Some(position) = position {
                if self.focused().map(|f| f.0) != Some(id) {
                    self.list
                        .scroll_to(position, gtk::ListScrollFlags::FOCUS, None);
                }
                on_stop = stop.then_some(id);
            }
        }
        let Some(clock) = self.list.frame_clock() else {
            return;
        };
        let adjustment = self.scroll.vadjustment();
        let lines: Vec<Rc<Line>> = self.lines.borrow().iter().map(|l| l.1.clone()).collect();
        let handler: Rc<Cell<Option<glib::SignalHandlerId>>> = Rc::default();
        let once = handler.clone();
        handler.set(Some(clock.connect_layout(move |clock| {
            adjustment.set_value(offset);
            if let Some(on_stop) = on_stop {
                // Once the list has handed out its rows again.
                let lines = lines.clone();
                glib::timeout_add_local_once(SETTLE, move || {
                    let line = lines
                        .iter()
                        .find(|l| l.id.get() == Some(on_stop) && l.widget.is_mapped());
                    if let Some(line) = line {
                        line.stop.grab_focus();
                    }
                });
            }
            if let Some(id) = once.take() {
                clock.disconnect(id);
            }
        })));
        clock.request_phase(gtk::gdk::FrameClockPhase::LAYOUT);
    }

    fn fill(&self, item: &gtk::ListItem, line: &Line) {
        let shown = self.shown.borrow();
        let Some(id) = item.item().as_ref().and_then(id_of) else {
            return;
        };
        let Some(row) = shown.rows.get(&id) else {
            return;
        };
        line.id.set(Some(id));
        line.name.set(&row.name);
        set_tip(&line.name, Some(&row.command));
        line.pid.set(&id.pid.to_string());
        line.tile.set(&row.app);
        line.app.set(&row.app);
        line.cpu.set(&percent(row.cpu));
        line.memory.set(&format::bytes(row.memory));
        line.gpu.set_visible(shown.gpu);
        line.gpu.set(&row.gpu.map_or_else(format::dash, percent));
        let rate = |v: Option<f64>| {
            v.map_or_else(format::dash, |v| {
                format::rate_cell(v, shown.units.rate, shown.units.decimals)
            })
        };
        line.disk.set(&rate(row.disk));
        line.network.set(&rate(row.network));
        line.age.set(&age(row.age));
        let protected = row.protected.is_some();
        line.stop.set_visible(!protected);
        line.lock.set_visible(protected);
        let why = row
            .protected
            .as_ref()
            .map(|why| format!("Cannot be stopped: {why}"));
        set_tip(&line.lock, why.as_deref());
        dress(
            &line.stop,
            shown.armed == Some(Button::Process(id)),
            shown.stopping.contains(&id),
            &format!("{}, process {}", row.name, id.pid),
        );
        item.set_accessible_label(&format!(
            "{}, process {} of {}, {} of memory, {} CPU",
            row.name,
            id.pid,
            row.app,
            format::bytes(row.memory),
            percent(row.cpu)
        ));
        let open = self.open.get() == Some(id);
        let facts = open.then(|| facts(row, &shown.home));
        let now = line.facts.borrow().as_ref().map(|f| f.0.clone());
        if now != facts {
            if let Some((_, grid)) = line.facts.take() {
                line.widget.remove(&grid);
            }
            if let Some(facts) = facts {
                let grid = fact_grid(&facts);
                line.widget.append(&grid);
                line.facts.replace(Some((facts, grid)));
            }
        }
    }

    #[cfg(debug_assertions)]
    pub fn activate(&self, n: u32) {
        self.list.emit_by_name::<()>("activate", &[&n]);
    }

    /// The rows listed, the rows built, the open one and the last refresh.
    #[cfg(debug_assertions)]
    pub fn debug(&self) -> String {
        let open = self
            .open
            .get()
            .map_or_else(|| "none".to_string(), String::from);
        let at = self.scroll.vadjustment().value();
        format!(
            "rows={} open={open} built={} scroll={at:.0} took={:.1}ms",
            self.sorted.n_items(),
            self.lines.borrow().len(),
            self.took.get().as_secs_f64() * 1000.0
        )
    }
}

trait CloneLines {
    /// The rows as they are now, so that filling one may not find the list borrowed.
    fn clone_lines(&self) -> Vec<(gtk::ListItem, Rc<Line>)>;
}

impl CloneLines for Vec<(glib::WeakRef<gtk::ListItem>, Rc<Line>)> {
    fn clone_lines(&self) -> Vec<(gtk::ListItem, Rc<Line>)> {
        self.iter()
            .filter_map(|(item, line)| Some((item.upgrade()?, line.clone())))
            .collect()
    }
}

/// What a row says once opened.
fn facts(row: &ProcRow, home: &str) -> Facts {
    let mut facts = vec![("Command", row.command.clone())];
    if let Some(folder) = &row.folder {
        facts.push(("Folder", format::folder(folder, home)));
    }
    facts.push(("User", row.user.clone()));
    facts.push(("Threads", row.threads.to_string()));
    if row.ppid > 0 {
        let started = match &row.parent {
            Some(name) => format!("{name} ({})", row.ppid),
            None => format!("Process {}", row.ppid),
        };
        facts.push(("Started by", started));
    }
    if let Some(why) = &row.protected {
        facts.push(("Cannot be stopped", why.clone()));
    }
    facts
}

/// The command on its own line, as it is long, and the rest in pairs.
fn fact_grid(facts: &[(&'static str, String)]) -> gtk::Grid {
    let grid = gtk::Grid::builder()
        .column_spacing(28)
        .column_homogeneous(true)
        .build();
    grid.add_css_class("glass-details");
    for (i, (name, value)) in facts.iter().enumerate() {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        line.add_css_class("glass-fact");
        let label = gtk::Label::builder().label(*name).xalign(0.0).build();
        label.add_css_class("glass-dim");
        let text = gtk::Label::builder()
            .label(value)
            .xalign(1.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(1)
            .tooltip_text(value)
            .build();
        line.append(&label);
        line.append(&text);
        let i = i as i32;
        if i == 0 {
            text.add_css_class("monospace");
            grid.attach(&line, 0, 0, 2, 1);
        } else {
            grid.attach(&line, (i - 1) % 2, (i - 1) / 2 + 1, 1, 1);
        }
    }
    grid
}

fn line(window: Weak<Window>) -> Line {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("glass-line");
    let widths = |at: ProcSort| COLUMNS.iter().find(|c| c.0 == at).map_or(0, |c| c.3);
    let column = |at: ProcSort| Text::new(widths(at));
    let name = column(ProcSort::Name);
    name.add_css_class("strong");
    name.set_hexpand(true);
    row.append(&name);
    let pid = column(ProcSort::Pid);
    pid.add_css_class("glass-dim");
    row.append(&pid);
    let apps = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    apps.set_size_request(widths(ProcSort::App), -1);
    apps.set_hexpand(false);
    let tile = Tile::new();
    let app = Text::new(widths(ProcSort::App) - 30);
    apps.append(&tile.widget);
    apps.append(&app);
    row.append(&apps);
    let cpu = column(ProcSort::Cpu);
    let memory = column(ProcSort::Memory);
    let gpu = column(ProcSort::Gpu);
    let disk = column(ProcSort::Disk);
    let network = column(ProcSort::Network);
    let age = column(ProcSort::Age);
    for label in [&cpu, &memory, &gpu, &disk, &network, &age] {
        row.append(label);
    }
    let end = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    end.set_size_request(STOP_WIDTH, -1);
    end.set_hexpand(false);
    let stop = gtk::Button::with_label("Stop");
    stop.add_css_class("glass-stop");
    stop.set_hexpand(true);
    stop.set_halign(gtk::Align::End);
    stop.set_valign(gtk::Align::Center);
    stop.set_tooltip_text(Some(CLOSES));
    let id: Rc<Cell<Option<ProcId>>> = Default::default();
    let chosen = id.clone();
    stop.connect_clicked(move |_| {
        if let (Some(window), Some(id)) = (window.upgrade(), chosen.get()) {
            window.press_stop(Button::Process(id));
        }
    });
    let lock = gtk::Image::from_icon_name("system-lock-screen-symbolic");
    lock.set_hexpand(true);
    lock.set_halign(gtk::Align::End);
    lock.set_margin_end(14);
    lock.add_css_class("glass-dim");
    end.append(&stop);
    end.append(&lock);
    row.append(&end);
    let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
    widget.append(&row);
    Line {
        widget,
        id,
        name,
        pid,
        tile,
        app,
        cpu,
        memory,
        gpu,
        disk,
        network,
        age,
        stop,
        lock,
        facts: Default::default(),
    }
}
