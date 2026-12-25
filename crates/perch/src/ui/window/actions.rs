//! Actions, the accelerators' targets, and widget signals.
use super::*;

impl Window {
    pub(super) fn add_action(self: &Rc<Self>, name: &str, run: impl Fn(&Rc<Window>) + 'static) {
        let action = gio::SimpleAction::new(name, None);
        let weak = self.weak();
        action.connect_activate(move |_, _| {
            if let Some(this) = weak.upgrade() {
                run(&this);
            }
        });
        self.window.add_action(&action);
    }

    /// An action holding a string, which toggle buttons show as chosen.
    fn add_choice(
        self: &Rc<Self>,
        name: &str,
        initial: &str,
        run: impl Fn(&Rc<Window>, &str) + 'static,
    ) {
        let action = gio::SimpleAction::new_stateful(
            name,
            Some(glib::VariantTy::STRING),
            &initial.to_variant(),
        );
        let weak = self.weak();
        action.connect_activate(move |_, value| {
            if let (Some(this), Some(value)) = (weak.upgrade(), value.and_then(|v| v.str())) {
                run(&this, value);
            }
        });
        self.window.add_action(&action);
    }

    pub(super) fn set_choice(&self, name: &str, value: &str) {
        let action = self.window.lookup_action(name);
        if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
            action.set_state(&value.to_variant());
        }
    }

    pub(super) fn add_actions(self: &Rc<Self>) {
        self.add_choice("page", Page::default().name(), |w, name| {
            // The old name of the page of forgotten apps: Apps, with those first.
            if name == "idle" {
                gtk::prelude::WidgetExt::activate_action(&w.window, "win.review", None).ok();
            } else if let Some(page) = Page::from_name(name) {
                w.go_to(page);
            }
        });
        self.add_action("next-page", |w| w.step_page(1));
        self.add_action("previous-page", |w| w.step_page(-1));
        self.add_choice("range", "five-minutes", |w, name| {
            let range = Range::ALL.into_iter().find(|&r| range_name(r) == name);
            if let Some(range) = range {
                w.set_range(range);
            }
        });
        self.add_choice("awake", "off", |w, choice| w.set_awake(choice));
        self.add_action("awake-toggle", |w| {
            let awake = w.data.borrow().totals.awake.is_some();
            w.set_awake(if awake { "off" } else { "60" });
        });
        let edit = gio::SimpleAction::new_stateful("edit-cards", None, &false.to_variant());
        let weak = self.weak();
        edit.connect_activate(move |action, _| {
            let on = !action.state().and_then(|s| s.get()).unwrap_or(false);
            action.set_state(&on.to_variant());
            if let Some(this) = weak.upgrade() {
                this.go_to(Page::Overview);
                this.render();
                // Done comes and goes with editing, so the keyboard needs a place.
                if on {
                    this.edit_button.grab_focus();
                } else {
                    this.stack.child_focus(gtk::DirectionType::TabForward);
                }
            }
        });
        self.window.add_action(&edit);
        self.add_action("search", search::open);
        // The list on screen has its own field; anywhere else, Apps has.
        self.add_action("filter", |w| {
            if let (Page::Processes, Some(procs)) = (w.page.get(), w.procs_page.get()) {
                procs.search.grab_focus();
                return;
            }
            w.go_to(Page::Apps);
            if let Some(apps) = w.apps_page.get() {
                apps.search.grab_focus();
            }
        });
        // Unused and longest idle first, from the Overview's notice.
        self.add_action("review", |w| {
            w.show_page(Page::Apps);
            if let Some(apps) = w.apps_page.get() {
                apps.table.sort_by_status();
                w.render();
                apps.table.focus_first();
            }
        });
        self.add_choice("apps-filter", "all", |w, name| {
            w.set_apps_filter(name);
            w.render();
        });
        self.add_choice("apps-view", "each", |w, name| {
            w.stacked.set(name == "stacked");
            w.set_choice("apps-view", name);
            w.render();
        });
        self.add_choice("show-app", "", |w, id| {
            if let Ok(id) = ProcId::try_from(id.to_string()) {
                w.show_app(id);
            }
        });
        self.add_choice("show-process", "", |w, id| {
            if let Ok(id) = ProcId::try_from(id.to_string()) {
                w.show_process(id);
            }
        });
        self.add_admin_action();
        self.add_action("sidebar", |w| {
            let compact = !w.sidebar.widget.has_css_class("compact");
            w.sidebar.set_compact(compact);
        });
        self.add_action("preferences", |w| w.show_preferences());
        self.add_action("about", |w| about::present(&w.window));
        self.add_action("retry", |w| {
            w.load_config();
            w.refresh();
        });
        self.add_action("refresh", |w| {
            w.hardware_fetched.set(None);
            w.ranged_fetched.set(None);
            w.live_fetched.set(None);
            w.unrecorded.set(false);
            w.load_config();
            w.refresh();
        });
        #[cfg(debug_assertions)]
        self.add_debug_actions();
    }

    pub(super) fn set_apps_filter(&self, name: &str) {
        self.apps_filter.set(Filter::from_name(name));
        self.set_choice("apps-filter", name);
    }

    fn step_page(self: &Rc<Self>, steps: isize) {
        let next = self.page.get().step(steps, &self.sidebar.shown());
        self.go_to(next);
    }

    fn set_range(self: &Rc<Self>, range: Range) {
        if self.range.replace(range) == range {
            return;
        }
        self.set_choice("range", range_name(range));
        self.histories.borrow_mut().ranged = None;
        self.ranged_fetched.set(None);
        self.render();
        self.refresh();
    }

    /// Lets `tests/shots.sh` and `tests/input.sh` do over D-Bus what needs a pointer,
    /// and ask where things stand.
    #[cfg(debug_assertions)]
    pub(super) fn add_debug_actions(self: &Rc<Self>) {
        self.add_action("debug-close", |w| w.window.close());
        // What clicking the nth row on screen does, and scrolling the page.
        type Hook = fn(&Rc<Window>, i32);
        let hooks: [(&str, Hook); 2] = [
            ("debug-expand", |w, n| {
                if let (Page::Processes, Some(procs)) = (w.page.get(), w.procs_page.get()) {
                    procs.activate(n.unsigned_abs());
                } else if let Some(row) = w.debug_row(n) {
                    row.emit_activate();
                }
            }),
            ("debug-scroll", |w, n| {
                let child = w.holders[w.page.get().index()].child();
                if let Some(scroll) = child.and_downcast::<gtk::ScrolledWindow>() {
                    scroll.vadjustment().set_value(n.into());
                }
            }),
        ];
        for (name, run) in hooks {
            let action = gio::SimpleAction::new(name, Some(glib::VariantTy::INT32));
            let weak = self.weak();
            action.connect_activate(move |_, value| {
                let value = value.and_then(|v| v.get::<i32>());
                if let (Some(this), Some(value)) = (weak.upgrade(), value) {
                    run(&this, value);
                }
            });
            self.window.add_action(&action);
        }
        // Xvfb has no window manager, so this stands for dragging the window's edge.
        let resize = gio::SimpleAction::new("debug-width", Some(glib::VariantTy::INT32));
        let window = self.window.downgrade();
        resize.connect_activate(move |_, width| {
            let width = width.and_then(|w| w.get::<i32>());
            if let (Some(window), Some(width)) = (window.upgrade(), width) {
                let height = match width {
                    1280 => 900,
                    1366 => 768,
                    1920.. => 1080,
                    _ => 820,
                };
                window.set_default_size(width, height);
            }
        });
        self.window.add_action(&resize);
        self.add_action("debug-state", |w| println!("{}", w.debug_state()));
        self.add_action("debug-smooth", |w| w.debug_smooth());
        self.add_action("debug-maximize", |w| w.window.maximize());
        self.add_action("debug-picture", |w| w.debug_picture());
    }

    /// Saves the window as its own renderer draws it at the screen's scale, to the file in
    /// `PERCH_PICTURE`.
    #[cfg(debug_assertions)]
    fn debug_picture(&self) {
        let (Some(renderer), Some(surface), Some(path)) = (
            self.window.renderer(),
            self.window.surface(),
            std::env::var_os("PERCH_PICTURE"),
        ) else {
            return;
        };
        let (width, height) = (self.window.width(), self.window.height());
        let scale = surface.scale() as f32;
        let snapshot = gtk::Snapshot::new();
        snapshot.scale(scale, scale);
        gtk::WidgetPaintable::new(Some(&self.window)).snapshot(
            &snapshot,
            f64::from(width),
            f64::from(height),
        );
        if let Some(node) = snapshot.to_node() {
            let saved = renderer.render_texture(node, None).save_to_png(path);
            println!("smooth picture at scale {scale}, saved: {}", saved.is_ok());
        }
    }

    /// Prints how long the frames after a change of page took.
    #[cfg(debug_assertions)]
    pub(super) fn debug_opening(&self, page: Page) {
        use std::time::Instant;
        let Some(clock) = self.window.frame_clock() else {
            return;
        };
        let (asked, began) = (Instant::now(), Rc::new(Cell::new(Instant::now())));
        let start = began.clone();
        let before = clock.connect_before_paint(move |_| start.set(Instant::now()));
        let most = Rc::new(Cell::new(0.0_f64));
        let (first, longest) = (Rc::new(Cell::new(0.0_f64)), most.clone());
        let shown = first.clone();
        let laid = Rc::new(Cell::new(0.0_f64));
        let (start, layout, most_laid) = (began.clone(), laid.clone(), Rc::new(Cell::new(0.0_f64)));
        let middle = clock.connect_layout(move |_| {
            layout.set(start.get().elapsed().as_secs_f64() * 1e3);
        });
        let longest_laid = most_laid.clone();
        let after = clock.connect_after_paint(move |_| {
            longest_laid.set(longest_laid.get().max(laid.get()));
            if shown.get() == 0.0 {
                shown.set(asked.elapsed().as_secs_f64() * 1e3);
            }
            longest.set(longest.get().max(began.get().elapsed().as_secs_f64() * 1e3));
        });
        glib::timeout_add_local_once(std::time::Duration::from_millis(1200), move || {
            clock.disconnect(before);
            clock.disconnect(middle);
            clock.disconnect(after);
            let (first, most) = (first.get(), most.get());
            println!(
                "smooth open={} shown after {first:.0} ms, longest frame {most:.0} ms (layout {:.0})", page.name(), most_laid.get());
        });
    }

    /// Scrolls the page on screen up and down for three seconds, as a finger would, and
    /// prints how long the frames took. See `tests/smooth.sh`.
    #[cfg(debug_assertions)]
    fn debug_smooth(self: &Rc<Self>) {
        use std::time::Instant;
        fn scroller(widget: &gtk::Widget) -> Option<gtk::ScrolledWindow> {
            if let Some(scroll) = widget.downcast_ref::<gtk::ScrolledWindow>() {
                let v = scroll.vadjustment();
                if scroll.is_mapped() && v.upper() > v.page_size() + 1.0 {
                    return Some(scroll.clone());
                }
            }
            let mut children = std::iter::successors(widget.first_child(), |c| c.next_sibling());
            children.find_map(|c| scroller(&c))
        }
        let page = self.page.get().name();
        let holder = &self.holders[self.page.get().index()];
        let Some(scroll) = scroller(holder.upcast_ref()) else {
            println!("smooth page={page} fits");
            return;
        };
        let Some(clock) = scroll.frame_clock() else {
            return;
        };
        // What each reading of the machine costs, on top of the frames.
        let refresh = Instant::now();
        self.render();
        let refresh = refresh.elapsed().as_secs_f64() * 1e3;
        let began: Rc<Cell<Option<Instant>>> = Rc::default();
        // Milliseconds of each frame, and those of them spent on layout.
        let work: Rc<RefCell<Vec<(f64, f64)>>> = Rc::default();
        let laid: Rc<Cell<f64>> = Rc::default();
        let start = began.clone();
        let before = clock.connect_before_paint(move |_| start.set(Some(Instant::now())));
        let (start, layout) = (began.clone(), laid.clone());
        let middle = clock.connect_layout(move |_| {
            layout.set(start.get().map_or(0.0, |s| s.elapsed().as_secs_f64() * 1e3));
        });
        let took = work.clone();
        let after = clock.connect_after_paint(move |_| {
            if let Some(start) = began.take() {
                took.borrow_mut()
                    .push((start.elapsed().as_secs_f64() * 1e3, laid.get()));
            }
        });
        let handlers = RefCell::new(Some([before, middle, after]));
        let renderer = self.window.renderer().map(|r| r.type_().name());
        let (first, frames) = (Cell::new(None), RefCell::new(Vec::<i64>::new()));
        scroll.add_tick_callback(move |scroll, clock| {
            let at = clock.frame_time();
            let start = first.get().unwrap_or(at);
            first.set(Some(start));
            frames.borrow_mut().push(at);
            let seconds = (at - start) as f64 / 1e6;
            let v = scroll.vadjustment();
            let room = v.upper() - v.page_size();
            // 1500 px a second, turning at either end.
            let along = (seconds * 1500.0) % (2.0 * room);
            v.set_value(if along > room { 2.0 * room - along } else { along });
            if seconds < 3.0 {
                return glib::ControlFlow::Continue;
            }
            for handler in handlers.take().into_iter().flatten() {
                clock.disconnect(handler);
            }
            let mut work = work.borrow().clone();
            let slow = work.iter().enumerate().filter(|(_, w)| w.0 > 20.0);
            let slow: Vec<_> = slow
                .map(|(i, w)| format!("{i}:{:.0}/{:.0}", w.0, w.1))
                .collect();
            println!("  slow frames, all/layout: {}", slow.join(" "));
            work.sort_by(|a, b| a.0.total_cmp(&b.0));
            let of = |part: f64| {
                let (all, layout) = work[((work.len() - 1) as f64 * part) as usize];
                format!("{all:.1} (layout {layout:.1})")
            };
            let frames = frames.borrow();
            let late = frames.windows(2).filter(|f| f[1] - f[0] > 25_000).count();
            println!(
                "smooth page={page} renderer={} fps={:.0} late={late} refresh={refresh:.1} ms: median={} p95={} most={}",
                renderer.unwrap_or("none"),
                (frames.len() - 1) as f64 / seconds,
                of(0.5),
                of(0.95),
                of(1.0),
            );
            glib::ControlFlow::Break
        });
    }

    #[cfg(debug_assertions)]
    fn debug_row(&self, n: i32) -> Option<gtk::ListBoxRow> {
        let table = &self.apps_page.get()?.table;
        table.row(n)
    }

    /// Whether the page on screen is taller than its room, then where the keyboard is.
    #[cfg(debug_assertions)]
    fn debug_state(&self) -> String {
        let child = self.holders[self.page.get().index()].child();
        let scrolls = child
            .and_downcast::<gtk::ScrolledWindow>()
            .is_some_and(|s| {
                let v = s.vadjustment();
                v.upper() > v.page_size() + 0.5
            });
        let (rows, open) = self
            .apps_page
            .get()
            .map_or((0, None), |apps| apps.table.debug());
        let open = open.map_or_else(|| "none".to_string(), String::from);
        let list = match (self.page.get(), self.procs_page.get()) {
            (Page::Processes, Some(procs)) => procs.debug(),
            _ => format!("rows={rows} open={open}"),
        };
        let histories = self.histories.borrow();
        let gpu = histories.live.iter().flat_map(|h| &h.gpu);
        let gaps = gpu.filter(|v| v.is_none()).count();
        format!(
            "page={} armed={} sidebar={} scrolls={scrolls} width={} height={} gaps={gaps} {list} focus={}",
            self.page.get().name(),
            self.stop.borrow().armed().is_some(),
            if self.sidebar.widget.has_css_class("compact") {
                "compact"
            } else {
                "wide"
            },
            self.window.width(),
            self.window.height(),
            self.debug_focus()
        )
    }

    /// Where the keyboard is, as one word the tests can match.
    #[cfg(debug_assertions)]
    fn debug_focus(&self) -> String {
        let Some(focus) = gtk::prelude::GtkWindowExt::focus(&self.window) else {
            return "none".to_string();
        };
        if focus.is_ancestor(&self.sidebar.list) {
            let row = focus.downcast_ref::<gtk::ListBoxRow>();
            let page = row.and_then(|r| self.sidebar.page_of(r));
            return format!("sidebar:{}", page.map_or("?", Page::name));
        }
        let line = self.procs_page.get().and_then(|p| p.focused());
        let line = line.map(|(id, _)| String::from(id));
        let row = focus
            .clone()
            .downcast::<gtk::ListBoxRow>()
            .ok()
            .or_else(|| {
                let row = focus.ancestor(gtk::ListBoxRow::static_type());
                row.and_downcast()
            });
        let button = focus
            .downcast_ref::<gtk::Button>()
            .and_then(|b| b.label().or_else(|| b.tooltip_text()));
        // A menu button's own tooltip is on the widget around what takes the focus.
        let button = button.or_else(|| {
            let around = focus.ancestor(gtk::MenuButton::static_type());
            around.and_then(|w| w.tooltip_text())
        });
        let what = button.map_or_else(|| focus.type_().name().to_string(), Into::into);
        match row.map(|r| r.widget_name().to_string()).or(line) {
            Some(id) => format!("{}@{id}", what.replace(' ', "_")),
            None => what.replace(' ', "_"),
        }
    }

    pub(super) fn watch_widgets(self: &Rc<Self>) {
        let weak = self.weak();
        self.sidebar.list.connect_row_selected(move |_, row| {
            let Some(this) = weak.upgrade() else { return };
            if let Some(page) = row.and_then(|r| this.sidebar.page_of(r)) {
                this.show_page(page);
            }
        });
        let weak = self.weak();
        self.sidebar.list.connect_row_activated(move |_, _| {
            if let Some(this) = weak.upgrade() {
                this.focus_content();
            }
        });
        let weak = self.weak();
        self.window.connect_suspended_notify(move |_| {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });
        for property in ["dark", "high-contrast"] {
            let weak = self.weak();
            adw::StyleManager::default().connect_notify_local(Some(property), move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.restyle();
                }
            });
        }
    }

    /// The theme changed: the colours and every graph follow.
    fn restyle(self: &Rc<Self>) {
        let config = self.config.borrow().current().cloned().unwrap_or_default();
        self.accent.set(&config.accent);
        self.glass.apply(config.background, config.glass);
        for page in Page::ALL {
            if let Some(spark) = self.sidebar.spark(page) {
                spark.redraw();
            }
        }
        if let Some(overview) = self.overview.get() {
            overview.redraw();
        }
        for page in self.resources.iter().filter_map(OnceCell::get) {
            page.redraw();
        }
        if let Some(apps) = self.apps_page.get() {
            apps.table.redraw();
        }
        self.render();
    }
}

pub(super) fn range_name(range: Range) -> &'static str {
    match range {
        Range::FiveMinutes => "five-minutes",
        Range::Hour => "hour",
        Range::TwelveHours => "twelve-hours",
    }
}
