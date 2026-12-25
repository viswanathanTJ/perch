//! A widget drawn with cairo that keeps what it drew. GTK's own drawing area hands the
//! drawing to the renderer, which goes through it again for every frame: with a page of
//! graphs, scrolling could not keep up. This one is a picture until its content changes.
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;
    use gtk::{cairo, gdk, graphene, gsk};
    use std::cell::{Cell, RefCell};

    type Draw = Box<dyn Fn(&cairo::Context, f64, f64)>;
    type Over = Box<dyn Fn(&gtk::Snapshot, f64, f64)>;

    /// What a picture was drawn for: its size in pixels and the scale.
    type Made = (i32, i32, f64);

    #[derive(Default)]
    pub struct Canvas {
        pub height: Cell<i32>,
        pub draw: RefCell<Option<Draw>>,
        pub under: RefCell<Option<Over>>,
        pub over: RefCell<Option<Over>>,
        pub kept: RefCell<Option<(Made, gdk::MemoryTexture)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "PerchCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Canvas {}

    impl WidgetImpl for Canvas {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let least = match orientation {
                gtk::Orientation::Vertical => self.height.get(),
                _ => 0,
            };
            (least, least, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let (width, height) = (widget.width(), widget.height());
            if width <= 0 || height <= 0 {
                return;
            }
            let surface = widget.native().and_then(|n| n.surface());
            // Twice as fine as the screen: at a scale such as 125% a scrolled page seldom
            // falls on whole pixels, and a picture of just that size would lose some.
            let scale = surface.map_or(1.0, |s| s.scale()) * 2.0;
            let pixels = |length: i32| (f64::from(length) * scale).ceil() as i32;
            let (across, down) = (pixels(width), pixels(height));
            if let Some(under) = &*self.under.borrow() {
                under(snapshot, f64::from(width), f64::from(height));
            }
            let made = (across, down, scale);
            if self.kept.borrow().as_ref().is_none_or(|k| k.0 != made) {
                let picture = self.picture(across, down, scale);
                self.kept.replace(picture.map(|picture| (made, picture)));
            }
            if let Some((_, picture)) = &*self.kept.borrow() {
                let shown = graphene::Rect::new(
                    0.0,
                    0.0,
                    (f64::from(across) / scale) as f32,
                    (f64::from(down) / scale) as f32,
                );
                snapshot.append_scaled_texture(picture, gsk::ScalingFilter::Linear, &shown);
            }
            if let Some(over) = &*self.over.borrow() {
                over(snapshot, f64::from(width), f64::from(height));
            }
        }
    }

    impl Canvas {
        fn picture(&self, across: i32, down: i32, scale: f64) -> Option<gdk::MemoryTexture> {
            let mut surface =
                cairo::ImageSurface::create(cairo::Format::ARgb32, across, down).ok()?;
            surface.set_device_scale(scale, scale);
            let cr = cairo::Context::new(&surface).ok()?;
            if let Some(draw) = &*self.draw.borrow() {
                let widget = self.obj();
                draw(&cr, f64::from(widget.width()), f64::from(widget.height()));
            }
            drop(cr);
            let stride = surface.stride() as usize;
            let bytes = glib::Bytes::from(&*surface.data().ok()?);
            // What cairo calls ARGB32 is a native-endian word.
            let format = match cfg!(target_endian = "little") {
                true => gdk::MemoryFormat::B8g8r8a8Premultiplied,
                false => gdk::MemoryFormat::A8r8g8b8Premultiplied,
            };
            Some(gdk::MemoryTexture::new(
                across, down, format, &bytes, stride,
            ))
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    /// `height` is the least it takes.
    pub fn new(height: i32, role: gtk::AccessibleRole) -> Canvas {
        let canvas: Canvas = glib::Object::builder()
            .property("accessible-role", role)
            .build();
        canvas.imp().height.set(height);
        canvas.set_hexpand(true);
        canvas
    }

    pub fn set_draw(&self, draw: impl Fn(&gtk::cairo::Context, f64, f64) + 'static) {
        self.imp().draw.replace(Some(Box::new(draw)));
    }

    /// Drawn under the picture and before it. Words belong here: in a picture they blur.
    pub fn set_under(&self, under: impl Fn(&gtk::Snapshot, f64, f64) + 'static) {
        self.imp().under.replace(Some(Box::new(under)));
    }

    /// Drawn over the picture at every frame, for what moves without it.
    pub fn set_over(&self, over: impl Fn(&gtk::Snapshot, f64, f64) + 'static) {
        self.imp().over.replace(Some(Box::new(over)));
    }

    /// Draws it all again, as its content has changed.
    pub fn redraw(&self) {
        self.imp().kept.take();
        self.queue_draw();
    }
}
