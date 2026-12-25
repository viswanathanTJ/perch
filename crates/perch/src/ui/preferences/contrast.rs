//! The surfaces preferences.css paints beyond the window's cards must read too.
use crate::model::palette::{self, Rgb, Rgba};
use crate::settings::ACCENTS;
use perch_proto::Background;

const BACKGROUNDS: [Background; 4] = [
    Background::Dusk,
    Background::Forest,
    Background::Ember,
    Background::Plain,
];

fn hex(colour: &str) -> Rgb {
    let part = |at| u8::from_str_radix(&colour[at..at + 2], 16).unwrap();
    Rgb(part(1), part(3), part(5))
}

#[test]
fn the_dialogs_read_on_every_background_at_both_ends_of_glass() {
    let mut worst = (21.0, String::new());
    for back in BACKGROUNDS {
        for (dark, glass, high) in (0..8).map(|i| (i & 1 == 1, (i & 2) * 50, i & 4 == 4)) {
            let s = palette::scheme(dark, glass, high);
            let (amber, red) = (hex("#f5b83d"), hex("#e01b24"));
            for part in palette::background(back, dark) {
                let card = palette::over(s.card, part);
                let tint = |of: Rgb, how: f64, under| palette::over(Rgba(of, how), under);
                let mut surfaces = vec![
                    ("tab", s.ink, tint(s.ink, 0.07, part)),
                    ("segment", s.ink, tint(s.ink, 0.07, card)),
                    ("hovered segment", s.ink, tint(s.ink, 0.13, card)),
                    ("chosen segment", s.on_ink, s.on),
                    ("chip", s.ink, palette::over(s.raise, card)),
                    ("amber limit", s.ink, tint(amber, 0.2, card)),
                    ("red limit", s.ink, tint(red, 0.18, card)),
                    // Also the stale pill, which is not filled.
                    ("warning line", s.warn, card),
                ];
                for (accent, _) in ACCENTS {
                    let chosen = tint(hex(accent), 0.2, card);
                    surfaces.push(("chosen result", s.ink, chosen));
                }
                for (what, text, under) in surfaces {
                    let ratio = palette::contrast(text, under);
                    if ratio < worst.0 {
                        let case = format!("{what} {back:?} dark={dark} glass={glass} hc={high}");
                        worst = (ratio, case);
                    }
                }
            }
        }
    }
    assert!(worst.0 >= 4.5, "{:.2}: {}", worst.0, worst.1);
}
