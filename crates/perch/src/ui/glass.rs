//! The colours the window paints, following the theme, the background and the glass
//! setting. `data/style.css` uses them by name.
use crate::model::palette;
use gtk::gdk;
use perch_proto::Background;

pub struct Glass {
    provider: gtk::CssProvider,
}

impl Glass {
    pub fn new() -> Glass {
        let provider = gtk::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
            gtk::style_context_add_provider_for_display(&display, &provider, priority);
        }
        Glass { provider }
    }

    pub fn apply(&self, background: Background, glass: u8) {
        let manager = adw::StyleManager::default();
        let css = palette::css(
            background,
            manager.is_dark(),
            glass,
            manager.is_high_contrast(),
        );
        self.provider.load_from_string(&css);
    }
}
