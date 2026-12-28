//! A theme that a person makes, and passes on as a text that every application of the family reads:
//!
//! ```json
//! { "name": "Night", "bg": "#0b0b0b", "fg": "#f4f1ea", "accent": "#e9b872", "over": { "line": "#2a2a2a" } }
//! ```
//!
//! Background, text and accent decide. The other nine follow from them, and `over` holds those that were set apart. A colour
//! is `0xRRGGBB` here and `#rrggbb` in the text.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod oklch;
pub use oklch::Oklch;

/// The names of those that follow, in the order of [`Apart`].
pub const FOLLOWING: [&str; 9] = ["dim", "faint", "line", "edge", "hover", "on", "ok", "warn", "bad"];

/// Those of the nine that were set apart.
pub type Apart = [Option<u32>; 9];

/// The most letters of a name.
const NAME: usize = 30;

/// What somebody made.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Theme {
    /// What a person reads. It may be empty.
    pub name: String,
    /// Background, text and accent.
    pub base: [u32; 3],
    /// Those of the others that do not follow.
    pub apart: Apart,
}

#[derive(Serialize, Deserialize)]
struct Text {
    #[serde(default)]
    name: String,
    bg: String,
    fg: String,
    accent: String,
    #[serde(default)]
    over: BTreeMap<String, String>,
}

impl Theme {
    /// Reads the text of one. `None` when it is none. A colour whose name nobody knows here is left out.
    pub fn read(text: &str) -> Option<Self> {
        let text: Text = serde_json::from_str(text).ok()?;
        let base = [read_colour(&text.bg)?, read_colour(&text.fg)?, read_colour(&text.accent)?];
        let mut apart = Apart::default();
        for (name, colour) in &text.over {
            let colour = read_colour(colour)?;
            if let Some(at) = FOLLOWING.iter().position(|one| one == name) {
                apart[at] = Some(colour);
            }
        }
        let name = text.name.chars().filter(|one| !one.is_control()).collect::<String>();
        Some(Self { name: name.trim().chars().take(NAME).collect(), base, apart })
    }

    /// The text of it.
    pub fn write(&self) -> String {
        let [bg, fg, accent] = self.base.map(write_colour);
        let over =
            FOLLOWING.iter().zip(self.apart).filter_map(|(name, one)| Some(((*name).to_owned(), write_colour(one?))));
        let text = Text { name: self.name.clone(), bg, fg, accent, over: over.collect() };
        serde_json::to_string_pretty(&text).unwrap_or_default()
    }

    /// All its colours.
    pub fn palette(&self) -> Palette {
        Palette::new(self.base, &self.apart)
    }
}

/// The twelve colours of a theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Palette {
    /// Background.
    pub bg: u32,
    /// Text.
    pub fg: u32,
    /// What is chosen, and what is to be pressed.
    pub accent: u32,
    /// Quiet text.
    pub dim: u32,
    /// Faint text.
    pub faint: u32,
    /// Fine lines.
    pub line: u32,
    /// Strong lines.
    pub edge: u32,
    /// Under the pointer.
    pub hover: u32,
    /// Selected.
    pub on: u32,
    /// Good.
    pub ok: u32,
    /// Asks for attention.
    pub warn: u32,
    /// Danger.
    pub bad: u32,
}

impl Palette {
    /// Those that follow from background, text and accent, but for the ones that were set apart.
    pub fn new([bg, fg, accent]: [u32; 3], apart: &Apart) -> Self {
        let dark = is_dark(bg);
        let by_ground = |on_dark, on_light| if dark { on_dark } else { on_light };
        let toward_text = |part| mix(bg, fg, part);
        let follow = [
            toward_text(0.62),
            toward_text(by_ground(0.46, 0.52)),
            toward_text(0.13),
            toward_text(0.26),
            toward_text(0.065),
            toward_text(0.14),
            if dark { 0x7ccf6b } else { 0x2c7a1f },
            if dark { 0xe8c34a } else { 0x8a6100 },
            if dark { 0xff6b61 } else { 0xc0271c },
        ];
        let mut all = follow.into_iter().zip(apart).map(|(follows, set)| set.unwrap_or(follows));
        let mut next = || all.next().unwrap_or(fg);
        Self {
            bg,
            fg,
            accent,
            dim: next(),
            faint: next(),
            line: next(),
            edge: next(),
            hover: next(),
            on: next(),
            ok: next(),
            warn: next(),
            bad: next(),
        }
    }
}

/// Whether light text belongs on this background.
pub fn is_dark(bg: u32) -> bool {
    luminance(bg) < 0.3
}

/// How far apart two colours are in brightness, from 1 to 21, as the WCAG measures it. 4.5 is the least for text.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `from`, with this part of the way gone to `to`.
pub fn mix(from: u32, to: u32, part: f64) -> u32 {
    let (from, to) = (channels(from), channels(to));
    pack([0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * part))
}

/// Reads `#rrggbb`.
pub fn read_colour(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#')?;
    let six = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    six.then(|| u32::from_str_radix(digits, 16).ok()).flatten()
}

/// Writes `#rrggbb`.
pub fn write_colour(colour: u32) -> String {
    format!("#{:06x}", colour & 0xff_ffff)
}

fn channels(colour: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from(colour >> shift & 0xff))
}

fn pack(channels: [f64; 3]) -> u32 {
    channels.into_iter().fold(0, |all, one| all << 8 | one.round().clamp(0., 255.) as u32)
}

/// The three channels as amounts of light, 0 to 1.
fn light(colour: u32) -> [f64; 3] {
    channels(colour).map(|c| {
        let c = c / 255.;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    })
}

fn luminance(colour: u32) -> f64 {
    let [r, g, b] = light(colour);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: [u32; 3] = [0x000000, 0xf2f2f0, 0xffffff];
    const WHITE: [u32; 3] = [0xffffff, 0x0d0d0d, 0x000000];

    #[test]
    fn a_theme_comes_back_from_its_text_as_it_went_in() {
        let mut apart = Apart::default();
        (apart[2], apart[8]) = (Some(0x2a2a2a), Some(0x00ff00));
        let theme = Theme { name: "Night \"sky\"".into(), base: [0x0b0b0b, 0xf4f1ea, 0xe9b872], apart };
        assert_eq!(Theme::read(&theme.write()), Some(theme.clone()));
        // Somebody who pastes it may have lost its lines.
        assert_eq!(Theme::read(&theme.write().replace('\n', " ")), Some(theme));
    }

    #[test]
    fn what_minerva_writes_is_read_and_what_nobody_knows_is_left_out() {
        let text = r##"{ "name": " Purple\u0007 ", "bg": "#1a1025", "fg": "#EEE6FF", "accent": "#b48cff",
            "over": { "line": "#3a2a55", "glow": "#ff00ff" } }"##;
        let theme = Theme::read(text).unwrap();
        assert_eq!((theme.name.as_str(), theme.base), ("Purple", [0x1a1025, 0xeee6ff, 0xb48cff]));
        assert_eq!(theme.apart.iter().flatten().count(), 1);
        assert_eq!(theme.palette().line, 0x3a2a55);
    }

    #[test]
    fn what_is_no_theme_is_refused_whole() {
        for text in [
            "",
            "#1a1025",
            "{}",
            r##"{"bg":"#1a1025","fg":"#eee6ff"}"##,
            r##"{"bg":"#1a1025","fg":"#eee6ff","accent":"purple"}"##,
            r##"{"bg":"#1a1025","fg":"#eee6ff","accent":"#b48cff","over":{"line":"#12"}}"##,
        ] {
            assert_eq!(Theme::read(text), None, "{text}");
        }
    }

    // The values of the mock that Minerva's owner accepted.
    #[test]
    fn the_colours_that_follow_are_those_of_the_mock() {
        let black = Palette::new(BLACK, &Apart::default());
        assert_eq!([black.dim, black.faint, black.line, black.edge], [0x969695, 0x6f6f6e, 0x1f1f1f, 0x3f3f3e]);
        assert_eq!([black.hover, black.on], [0x101010, 0x222222]);
        let white = Palette::new(WHITE, &Apart::default());
        assert_eq!([white.dim, white.faint, white.line, white.edge], [0x696969, 0x818181, 0xe0e0e0, 0xc0c0c0]);
        assert_eq!([white.hover, white.on], [0xefefef, 0xdddddd]);
        for all in [black, white] {
            for text in [all.dim, all.ok, all.warn, all.bad] {
                assert!(contrast(text, all.bg) >= 4.5, "{text:06x} on {:06x}", all.bg);
            }
        }
    }

    #[test]
    fn a_colour_is_read_only_when_it_is_whole() {
        assert_eq!(read_colour(" #A0b1C2"), Some(0xa0b1c2));
        assert_eq!(write_colour(0x00b1c2), "#00b1c2");
        for text in ["", "#", "#fff", "a0b1c2", "#a0b1cg", "#a0b1c2d", "#+a0b1c"] {
            assert_eq!(read_colour(text), None, "{text}");
        }
    }
}
