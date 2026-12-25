//! The pages, each resource with its value now and a small graph of the last five minutes.
use super::spark::Spark;
use crate::model::Page;
use gtk::glib;
use gtk::prelude::*;

/// As tall as lets every page fit a 768 px high screen without scrolling.
const SPARK_HEIGHT: i32 = 36;

struct Row {
    page: Page,
    row: gtk::ListBoxRow,
    name: gtk::Label,
    value: gtk::Label,
    spark: Option<Spark>,
}

pub struct Sidebar {
    pub widget: gtk::Box,
    pub list: gtk::ListBox,
    brand: gtk::Label,
    rows: Vec<Row>,
}

impl Sidebar {
    pub fn new() -> Sidebar {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 8);
        widget.add_css_class("glass-side");

        let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        top.add_css_class("brand");
        let logo = gtk::Image::from_icon_name(perch_proto::APP_ID);
        logo.set_pixel_size(26);
        logo.set_accessible_role(gtk::AccessibleRole::Presentation);
        let brand = gtk::Label::new(Some("Perch"));
        top.append(&logo);
        top.append(&brand);
        // Empty space here moves the window, as a title bar does.
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&top));
        widget.append(&handle);

        let list = gtk::ListBox::new();
        list.add_css_class("glass-nav");
        list.update_property(&[gtk::accessible::Property::Label("Pages")]);
        let rows: Vec<Row> = Page::ALL.into_iter().map(row).collect();
        for row in &rows {
            list.append(&row.row);
        }
        list.set_header_func(|row, _| {
            let first_resource = row.index() == Page::Cpu.index() as i32;
            let line = first_resource.then(|| gtk::Separator::new(gtk::Orientation::Horizontal));
            row.set_header(line.as_ref());
        });
        // Down from the last page goes to the first, and Up the other way.
        list.connect_keynav_failed(|list, direction| {
            let mut rows = (0..)
                .map_while(|i| list.row_at_index(i))
                .filter(|r| r.get_visible());
            let to = match direction {
                gtk::DirectionType::Down => rows.next(),
                gtk::DirectionType::Up => rows.last(),
                _ => None,
            };
            let Some(row) = to else {
                return glib::Propagation::Proceed;
            };
            list.select_row(Some(&row));
            row.grab_focus();
            glib::Propagation::Stop
        });
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        widget.append(&scroll);
        Sidebar {
            widget,
            list,
            brand,
            rows,
        }
    }

    fn row_of(&self, page: Page) -> &Row {
        &self.rows[page.index()]
    }

    pub fn select(&self, page: Page) {
        let row = &self.row_of(page).row;
        if self.list.selected_row().as_ref() != Some(row) {
            self.list.select_row(Some(row));
        }
    }

    pub fn page_of(&self, row: &gtk::ListBoxRow) -> Option<Page> {
        self.rows.iter().find(|r| r.row == *row).map(|r| r.page)
    }

    pub fn show(&self, page: Page, shown: bool) {
        self.row_of(page).row.set_visible(shown);
    }

    /// The pages that can be reached, in order.
    pub fn shown(&self) -> Vec<Page> {
        let visible = self.rows.iter().filter(|r| r.row.get_visible());
        visible.map(|r| r.page).collect()
    }

    pub fn set_value(&self, page: Page, value: &str) {
        let row = self.row_of(page);
        if row.value.text() == value {
            return;
        }
        row.value.set_text(value);
        let title = format!("{} {value}", page.title());
        row.row
            .update_property(&[gtk::accessible::Property::Label(title.trim_end())]);
    }

    pub fn spark(&self, page: Page) -> Option<&Spark> {
        self.row_of(page).spark.as_ref()
    }

    /// Icons alone, for a narrow window.
    pub fn set_compact(&self, compact: bool) {
        self.brand.set_visible(!compact);
        for row in &self.rows {
            row.name.set_visible(!compact);
            row.value.set_visible(!compact);
            if let Some(spark) = &row.spark {
                spark.widget.set_visible(!compact);
            }
        }
        if compact {
            self.widget.add_css_class("compact");
        } else {
            self.widget.remove_css_class("compact");
        }
    }
}

fn row(page: Page) -> Row {
    let grid = gtk::Grid::builder().column_spacing(10).build();
    let icon = gtk::Image::from_icon_name(&page.icon());
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    if let Some(kind) = page.resource() {
        icon.add_css_class(&format!("ink-{}", format!("{kind:?}").to_lowercase()));
    }
    let name = gtk::Label::builder()
        .label(page.title())
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let value = gtk::Label::new(None);
    value.add_css_class("glass-dim");
    value.add_css_class("numeric");
    grid.attach(&icon, 0, 0, 1, 1);
    grid.attach(&name, 1, 0, 1, 1);
    grid.attach(&value, 2, 0, 1, 1);
    let spark = page.resource().map(|_| Spark::new(SPARK_HEIGHT));
    if let Some(spark) = &spark {
        grid.attach(&spark.widget, 0, 1, 3, 1);
    }
    let row = gtk::ListBoxRow::builder().child(&grid).build();
    row.set_tooltip_text(Some(page.title()));
    row.update_property(&[gtk::accessible::Property::Label(page.title())]);
    Row {
        page,
        row,
        name,
        value,
        spark,
    }
}
