//! The window's colours, from the approved design, and how readable they are.
use perch_proto::Background;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// A colour and how opaque it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba(pub Rgb, pub f64);

/// What a series is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Cpu,
    Memory,
    Cache,
    Gpu,
    Disk,
    Write,
    Network,
    Upload,
    Battery,
    /// An app's own colour, 1..=7.
    App(u8),
    /// Everything else, and what belongs to no one app.
    Rest,
}

pub struct Scheme {
    pub ink: Rgb,
    pub dim: Rgb,
    pub line: Rgba,
    pub edge: Rgba,
    pub card: Rgba,
    pub raise: Rgba,
    pub solid: Rgb,
    pub on: Rgb,
    pub on_ink: Rgb,
    pub good: Rgb,
    pub warn: Rgb,
}

const WHITE: Rgb = Rgb(255, 255, 255);

/// `glass` is 0..=100: how far the cards stand out. High contrast gets solid cards.
pub fn scheme(dark: bool, glass: u8, high_contrast: bool) -> Scheme {
    let strength = f64::from(glass.min(100)) / 100.0;
    let mut scheme = if dark {
        Scheme {
            ink: Rgb(0xf1, 0xf5, 0xf9),
            dim: Rgb(0xd5, 0xde, 0xe8),
            line: Rgba(WHITE, 0.10),
            edge: Rgba(WHITE, 0.17),
            card: Rgba(WHITE, 0.02 + strength * 0.085),
            raise: Rgba(WHITE, 0.10),
            solid: Rgb(0x20, 0x2a, 0x36),
            on: Rgb(0xbf, 0xe0, 0xff),
            on_ink: Rgb(0x0d, 0x24, 0x38),
            good: Rgb(0x8e, 0xe8, 0xb6),
            warn: Rgb(0xff, 0xd2, 0x8a),
        }
    } else {
        Scheme {
            ink: Rgb(0x16, 0x20, 0x2b),
            dim: Rgb(0x3c, 0x49, 0x59),
            line: Rgba(Rgb(0x16, 0x20, 0x2b), 0.13),
            edge: Rgba(WHITE, 0.85),
            card: Rgba(WHITE, 0.86 - strength * 0.40),
            raise: Rgba(WHITE, 0.72),
            solid: Rgb(0xf5, 0xf8, 0xfb),
            on: Rgb(0x14, 0x59, 0x8f),
            on_ink: WHITE,
            good: Rgb(0x14, 0x5a, 0x37),
            warn: Rgb(0x75, 0x3f, 0x00),
        }
    };
    if high_contrast {
        let border = if dark { WHITE } else { Rgb(0, 0, 0) };
        scheme.card = Rgba(scheme.solid, 1.0);
        scheme.line = Rgba(border, 0.5);
        scheme.edge = Rgba(border, 0.5);
    }
    scheme
}

/// The base colour and the three glows over it.
pub fn background(back: Background, dark: bool) -> [Rgb; 4] {
    let hex = |v: u32| Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let colors = match (back, dark) {
        (Background::Dusk, false) => [0xcfdcec, 0xa9cdf2, 0xdcc6ec, 0xb9e0dc],
        (Background::Dusk, true) => [0x131c2b, 0x1d4a70, 0x47305f, 0x14494d],
        (Background::Forest, false) => [0xd3e2d8, 0xa8d6b8, 0xd8e2ad, 0xb0d8df],
        (Background::Forest, true) => [0x111e1a, 0x1b4f3a, 0x414a1e, 0x174652],
        (Background::Ember, false) => [0xefdcd2, 0xf5bfa2, 0xefb9c8, 0xf1dba6],
        (Background::Ember, true) => [0x221815, 0x6a3420, 0x5c2740, 0x544019],
        (Background::Plain, false) => [0xdfe4e9; 4],
        (Background::Plain, true) => [0x171b20; 4],
    };
    colors.map(hex)
}

pub fn series(ink: Ink, dark: bool) -> Rgb {
    let (light, night) = match ink {
        Ink::Cpu => (0x1f69c8, 0x69aefc),
        Ink::Memory => (0x8a3fa8, 0xd592f2),
        Ink::Cache => (0x9d8bb5, 0x8d7ba6),
        Ink::Gpu => (0xb2501a, 0xff9f68),
        Ink::Disk => (0x0e7480, 0x4fcbd6),
        Ink::Write => (0x9a5a00, 0xf2c063),
        Ink::Network => (0x1f7d45, 0x67d68f),
        Ink::Upload => (0x7a4bc0, 0xbda0fb),
        Ink::Battery => (0x7a6400, 0xead162),
        Ink::App(1) => (0x1f69c8, 0x5aa5ff),
        Ink::App(2) => (0x0b7f7b, 0x35c9bd),
        Ink::App(3) => (0xa76a00, 0xf5b83d),
        Ink::App(4) => (0xc2401f, 0xff7d59),
        Ink::App(5) => (0x7645c4, 0xb18cff),
        Ink::App(6) => (0x4b7a13, 0xa2d149),
        Ink::App(7) => (0xb5307b, 0xfa84bd),
        Ink::App(_) | Ink::Rest => (0x77838f, 0x8794a1),
    };
    let v = if dark { night } else { light };
    Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const APP_COLOURS: u8 = 7;

thread_local! {
    /// The colours of the apps a graph has shown side by side.
    static GIVEN: RefCell<HashMap<String, u8>> = RefCell::default();
}

/// The colour an app's name leads to by itself.
fn usual(name: &str) -> u8 {
    let hash = name.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    (hash % u32::from(APP_COLOURS)) as u8 + 1
}

/// One colour for an app's name, in every graph and table.
pub fn app_ink(name: &str) -> Ink {
    let given = GIVEN.with_borrow(|g| g.get(name).copied());
    Ink::App(given.unwrap_or_else(|| usual(name)))
}

/// Gives apps about to share a graph colours that differ, as far as there are enough. An
/// app that has one keeps it: one that changed would be harder to follow than two alike.
pub fn tell_apart<'a>(names: impl Iterator<Item = &'a str> + Clone) {
    GIVEN.with_borrow_mut(|given| {
        for name in names.clone() {
            if given.contains_key(name) {
                continue;
            }
            let taken: Vec<u8> = names
                .clone()
                .filter_map(|n| given.get(n).copied())
                .collect();
            let used = |c: u8| given.values().filter(|&&v| v == c).count();
            let first = usual(name);
            let colour = (1..=APP_COLOURS)
                .min_by_key(|&c| (taken.contains(&c), c != first, used(c)))
                .unwrap_or(first);
            given.insert(name.to_string(), colour);
        }
    });
}

#[cfg(test)]
/// `top` laid over an opaque `bottom`.
pub fn over(top: Rgba, bottom: Rgb) -> Rgb {
    let mix = |t: u8, b: u8| (f64::from(t) * top.1 + f64::from(b) * (1.0 - top.1)).round() as u8;
    Rgb(
        mix(top.0 .0, bottom.0),
        mix(top.0 .1, bottom.1),
        mix(top.0 .2, bottom.2),
    )
}

#[cfg(test)]
/// The WCAG contrast ratio, 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let luminance = |c: Rgb| {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.0) + 0.7152 * channel(c.1) + 0.0722 * channel(c.2)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The colours as GTK CSS, under the names `style.css` uses.
pub fn css(back: Background, dark: bool, glass: u8, high_contrast: bool) -> String {
    let s = scheme(dark, glass, high_contrast);
    let [base, one, two, three] = background(back, dark);
    let rgb = |c: Rgb| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    let rgba = |c: Rgba| format!("rgba({}, {}, {}, {:.3})", c.0 .0, c.0 .1, c.0 .2, c.1);
    [
        ("perch_b0", rgb(base)),
        ("perch_b1", rgb(one)),
        ("perch_b2", rgb(two)),
        ("perch_b3", rgb(three)),
        ("perch_ink", rgb(s.ink)),
        ("perch_dim", rgb(s.dim)),
        ("perch_line", rgba(s.line)),
        ("perch_edge", rgba(s.edge)),
        ("perch_card", rgba(s.card)),
        ("perch_raise", rgba(s.raise)),
        ("perch_solid", rgb(s.solid)),
        ("perch_on", rgb(s.on)),
        ("perch_on_ink", rgb(s.on_ink)),
        ("perch_good", rgb(s.good)),
        ("perch_warn", rgb(s.warn)),
    ]
    .into_iter()
    .chain(
        [
            ("perch_cpu", Ink::Cpu),
            ("perch_memory", Ink::Memory),
            ("perch_gpu", Ink::Gpu),
            ("perch_disk", Ink::Disk),
            ("perch_network", Ink::Network),
            ("perch_battery", Ink::Battery),
            ("perch_cache", Ink::Cache),
            ("perch_rest", Ink::Rest),
            ("perch_app1", Ink::App(1)),
            ("perch_app2", Ink::App(2)),
            ("perch_app3", Ink::App(3)),
            ("perch_app4", Ink::App(4)),
            ("perch_app5", Ink::App(5)),
            ("perch_app6", Ink::App(6)),
            ("perch_app7", Ink::App(7)),
        ]
        .map(|(name, ink)| (name, rgb(series(ink, dark)))),
    )
    .map(|(name, value)| format!("@define-color {name} {value};\n"))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every text colour, on the barest background and on a card over each part of it.
    #[test]
    fn text_reads_on_every_background_at_any_glass() {
        let backs = [
            Background::Dusk,
            Background::Forest,
            Background::Ember,
            Background::Plain,
        ];
        let mut worst = (21.0, String::new());
        for back in backs {
            for (dark, glass, high) in [false, true].into_iter().flat_map(|dark| {
                [0, 60, 100]
                    .into_iter()
                    .flat_map(move |glass| [(dark, glass, false), (dark, glass, true)])
            }) {
                let s = scheme(dark, glass, high);
                for part in background(back, dark) {
                    let card = over(s.card, part);
                    // What is raised holds ink only: dim there is too faint in the dark.
                    let raised = over(s.raise, card);
                    let pairs = [
                        ("ink", s.ink, part),
                        ("dim", s.dim, part),
                        ("ink", s.ink, card),
                        ("dim", s.dim, card),
                        ("ink raised", s.ink, raised),
                        ("ink raised off a card", s.ink, over(s.raise, part)),
                        ("on", s.on, card),
                        ("good", s.good, card),
                        ("warn", s.warn, card),
                        ("on ink", s.on_ink, s.on),
                        ("dim solid", s.dim, s.solid),
                    ];
                    for (what, text, under) in pairs {
                        let ratio = contrast(text, under);
                        if ratio < worst.0 {
                            worst = (ratio, format!("{what} {back:?} dark={dark} glass={glass}"));
                        }
                    }
                }
            }
        }
        assert!(worst.0 >= 4.5, "{:.2}: {}", worst.0, worst.1);
    }

    #[test]
    fn high_contrast_cards_are_solid() {
        assert_eq!(scheme(true, 0, true).card.1, 1.0);
        assert!(scheme(true, 0, false).card.1 < scheme(true, 100, false).card.1);
        assert!(scheme(false, 100, false).card.1 < scheme(false, 0, false).card.1);
    }

    #[test]
    fn apps_that_share_a_graph_differ_and_then_keep_their_colour() {
        let names = ["s1", "s2", "s3", "s4", "s5", "s6", "s7"];
        tell_apart(names.into_iter());
        let colours = names.map(app_ink);
        for (i, a) in colours.iter().enumerate() {
            assert!(!colours[..i].contains(a), "{colours:?}");
        }
        tell_apart(["other", "s7", "s1"].into_iter());
        assert_eq!(names.map(app_ink), colours);
        assert!(![colours[6], colours[0]].contains(&app_ink("other")));
    }

    #[test]
    fn an_app_keeps_its_colour() {
        assert_eq!(app_ink("Firefox"), app_ink("Firefox"));
        for name in ["", "a", "Firefox", "VS Code", "node"] {
            assert!(matches!(app_ink(name), Ink::App(1..=7)));
        }
    }
}
