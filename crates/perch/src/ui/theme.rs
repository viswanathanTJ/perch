//! Light or dark, and the configured accent on top of it.
use gtk::gdk;
use perch_proto::Theme;

/// Forces light or dark, or goes back to the system's preference, which libadwaita reads
/// from GSettings here: `main` turns the portal off.
pub fn set_scheme(theme: Theme) {
    adw::StyleManager::default().set_color_scheme(match theme {
        Theme::System => adw::ColorScheme::Default,
        Theme::Light => adw::ColorScheme::ForceLight,
        Theme::Dark => adw::ColorScheme::ForceDark,
    });
}

pub struct Accent {
    provider: gtk::CssProvider,
}

impl Accent {
    pub fn new() -> Accent {
        let provider = gtk::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1;
            gtk::style_context_add_provider_for_display(&display, &provider, priority);
            // libadwaita loads style.css by itself; the rest has to be asked for.
            let preferences = gtk::CssProvider::new();
            preferences.load_from_resource("/org/perch/Perch/preferences.css");
            gtk::style_context_add_provider_for_display(
                &display,
                &preferences,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        Accent { provider }
    }

    /// `hex` is already validated by `Config::sanitized`.
    pub fn set(&self, hex: &str) {
        let dark = adw::StyleManager::default().is_dark();
        // On dark backgrounds the raw accent is too dim for text.
        let text = if dark {
            format!("mix({hex}, white, 0.35)")
        } else {
            hex.to_string()
        };
        let mut css =
            format!("@define-color accent_bg_color {hex};\n@define-color accent_color {text};\n");
        // libadwaita on GTK 4.16+ reads CSS variables, which older GTK cannot parse.
        if gtk::minor_version() >= 16 {
            css.push_str(&format!(
                ":root {{ --accent-bg-color: {hex}; --accent-color: {text}; }}\n"
            ));
        }
        self.provider.load_from_string(&css);
    }
}
