//! Which page is on screen and where the keyboard goes.
use super::*;

impl Window {
    /// Makes the page's widgets, the first time it is wanted.
    pub(super) fn build(self: &Rc<Self>, page: Page) {
        let holder = &self.holders[page.index()];
        if holder.child().is_some() {
            return;
        }
        if let Some(kind) = page.resource() {
            let resource =
                self.resources[page.index()].get_or_init(|| ResourcePage::new(kind, self.weak()));
            resource.set_narrow(self.narrow.get());
            holder.set_child(Some(&resource.widget));
            return;
        }
        match page {
            Page::Overview => {
                let overview = self.overview.get_or_init(|| Overview::new(self.weak()));
                overview.set_narrow(self.narrow.get());
                holder.set_child(Some(&overview.widget));
            }
            Page::Apps => {
                let apps = self
                    .apps_page
                    .get_or_init(|| AppsCard::new(self.weak(), None));
                apps.set_narrow(self.narrow.get());
                holder.set_child(Some(&self.scroller(&apps.card.widget)));
            }
            Page::Processes => {
                let procs = self.procs_page.get_or_init(|| ProcsPage::new(self.weak()));
                procs.set_narrow(self.narrow.get());
                // Only the list scrolls, so that it builds no more rows than show.
                holder.set_child(Some(&procs.widget));
            }
            Page::Startup => {
                let startup = self.startup.get_or_init(|| Startup::new(self.weak()));
                holder.set_child(Some(&self.scroller(&startup.widget)));
            }
            Page::Installed => {
                let installed = self.installed.get_or_init(|| Installed::new(self.weak()));
                holder.set_child(Some(&self.scroller(&installed.widget)));
            }
            _ => {}
        }
    }

    fn scroller(self: &Rc<Self>, child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
        let scroll = scrolled(child);
        let weak = self.weak();
        scroll.vadjustment().connect_value_changed(move |_| {
            if let Some(this) = weak.upgrade() {
                this.scrolling();
            }
        });
        scroll
    }

    pub(super) fn show_page(self: &Rc<Self>, page: Page) {
        if self.page.replace(page) == page {
            return;
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("PERCH_SMOOTH").is_some() {
            self.debug_opening(page);
        }
        self.stop.borrow_mut().disarm();
        self.build(page);
        self.stack.set_visible_child_name(page.name());
        self.sidebar.select(page);
        match (page, self.startup.get(), self.installed.get()) {
            (Page::Startup, Some(startup), _) => startup.shown(),
            (Page::Installed, _, Some(installed)) => installed.shown(),
            _ => {}
        }
        self.render();
        self.refresh();
    }

    /// A page asked for by key or by a link: shown, with the keyboard in it.
    pub(in crate::ui) fn go_to(self: &Rc<Self>, page: Page) {
        {
            // Once the service has answered, a page it has nothing for is not reachable.
            let hardware = self.hardware.borrow();
            let waiting = matches!(*hardware, HardwareState::Waiting);
            let totals = &self.data.borrow().totals;
            if !waiting && !hardware.lists(page, totals, self.page.get()) {
                return;
            }
        }
        let from_sidebar = self.in_sidebar();
        self.show_page(page);
        match from_sidebar {
            true => self.focus_sidebar(),
            false => self.focus_content(),
        }
    }

    pub(super) fn in_sidebar(&self) -> bool {
        gtk::prelude::GtkWindowExt::focus(&self.window)
            .is_some_and(|w| w.is_ancestor(&self.sidebar.list))
    }

    pub(in crate::ui) fn focus_sidebar(&self) {
        if let Some(row) = self.sidebar.list.selected_row() {
            row.grab_focus();
        }
    }

    /// Opens Apps with one app's row open and the keyboard on it.
    pub(in crate::ui) fn show_app(self: &Rc<Self>, id: ProcId) {
        self.set_apps_filter("all");
        self.show_page(Page::Apps);
        if let Some(apps) = self.apps_page.get() {
            apps.search.set_text("");
            apps.table.show(id);
        }
    }

    /// Opens Processes with this one's row open, in view and holding the keyboard.
    pub(in crate::ui) fn show_process(self: &Rc<Self>, id: ProcId) {
        self.set_apps_filter("all");
        self.show_page(Page::Processes);
        let found = self.procs_page.get().is_some_and(|procs| procs.show(id));
        if !found {
            self.toast("That process has ended");
        }
    }

    /// Into the page: its first row or button.
    pub(super) fn focus_content(&self) {
        if let (Page::Apps, Some(apps)) = (self.page.get(), self.apps_page.get()) {
            apps.table.focus_first();
        } else if let (Page::Processes, Some(procs)) = (self.page.get(), self.procs_page.get()) {
            procs.focus_first();
        } else if let Some(content) = self.holders[self.page.get().index()].child() {
            content.child_focus(gtk::DirectionType::TabForward);
        }
    }
}

/// For a page that may be taller than the window.
fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let body = adw::Bin::builder().child(child).build();
    body.add_css_class("glass-page");
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&body)
        .build()
}
