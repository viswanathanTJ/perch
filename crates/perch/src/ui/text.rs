//! One line of text of a fixed width, for the tables. A label asks for its table to be
//! laid out again whenever its words change, and measures them several times over. With
//! hundreds of figures changing under a moving list that took most of every frame.
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene, pango};

mod imp {
    use super::*;
    use std::cell::{Cell, OnceCell, RefCell};

    #[derive(Default)]
    pub struct Text {
        pub width: Cell<i32>,
        /// 0 for the start of the line, 0.5 for its middle.
        pub align: Cell<f32>,
        pub text: RefCell<String>,
        /// Shares the widget's context, so it follows the font by itself.
        pub layout: OnceCell<pango::Layout>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Text {
        const NAME: &'static str = "PerchText";
        type Type = super::Text;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Text {}

    impl WidgetImpl for Text {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let size = match orientation {
                gtk::Orientation::Horizontal => self.width.get(),
                _ => {
                    // By the font alone, whatever the words are.
                    let metrics = self.obj().pango_context().metrics(None, None);
                    pango::units_to_double(metrics.ascent() + metrics.descent()).ceil() as i32
                }
            };
            (size, size, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let text = self.text.borrow();
            if text.is_empty() {
                return;
            }
            let layout = self.layout.get_or_init(|| {
                let layout = widget.create_pango_layout(None);
                layout.set_single_paragraph_mode(true);
                layout.set_ellipsize(pango::EllipsizeMode::End);
                // Figures of one width, so that columns line up.
                let figures = pango::AttrList::new();
                figures.insert(pango::AttrFontFeatures::new("tnum"));
                layout.set_attributes(Some(&figures));
                layout
            });
            if layout.text() != text.as_str() {
                layout.set_text(&text);
            }
            layout.set_width(widget.width() * pango::SCALE);
            let (width, height) = layout.pixel_size();
            let x = (widget.width() - width) as f32 * self.align.get();
            let y = (widget.height() - height) as f32 / 2.0;
            snapshot.save();
            snapshot.translate(&graphene::Point::new(x.max(0.0).round(), y.round()));
            snapshot.append_layout(layout, &widget.color());
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    pub struct Text(ObjectSubclass<imp::Text>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Text {
    pub fn new(width: i32) -> Text {
        let text: Text = glib::Object::builder()
            .property("accessible-role", gtk::AccessibleRole::Label)
            .build();
        text.imp().width.set(width);
        text
    }

    /// Only its picture changes, never its size.
    pub fn set(&self, text: &str) {
        if *self.imp().text.borrow() == text {
            return;
        }
        self.imp().text.replace(text.to_string());
        self.update_property(&[gtk::accessible::Property::Label(text)]);
        self.queue_draw();
    }

    pub fn centre(&self) {
        self.imp().align.set(0.5);
    }
}

/// Changes a tooltip only when it says something else.
pub fn set_tip(widget: &impl IsA<gtk::Widget>, tip: Option<&str>) {
    if widget.tooltip_text().as_deref() != tip {
        widget.set_tooltip_text(tip);
    }
}
