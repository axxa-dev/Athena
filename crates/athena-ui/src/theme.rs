//! The pages a person chooses from, the accent on them, and the page they make themselves.
use crate::text::{Text, plain, t};
use athena_api::Sentence;

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub background: Rgb,
    /// A card.
    pub surface: Rgb,
    /// What sits on a card: a chip, a quiet button.
    pub raised: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    /// The one colour that means "active" and "do this".
    pub accent: Rgb,
    /// Text on the accent.
    pub accent_ink: Rgb,
    /// Something is asking for an answer.
    pub attention: Rgb,
    pub danger: Rgb,
}

const AURIC: Palette = Palette {
    background: (0, 0, 0),
    surface: (16, 16, 16),
    raised: (29, 29, 29),
    border: (46, 46, 46),
    text: (244, 241, 234),
    muted: (168, 169, 169),
    accent: (157, 231, 189),
    accent_ink: (11, 26, 20),
    attention: (240, 199, 133),
    danger: (240, 138, 133),
};

pub const DARK: Palette = Palette {
    background: (0x10, 0x17, 0x15),
    surface: (0x17, 0x22, 0x1f),
    raised: (0x20, 0x2e, 0x2a),
    border: (0x2a, 0x3b, 0x36),
    text: (0xe8, 0xf1, 0xec),
    muted: (0x8f, 0xa3, 0x9a),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
    attention: (0xf2, 0xc8, 0x79),
    danger: (0xf0, 0x8a, 0x85),
};

pub const LIGHT: Palette = Palette {
    background: (0xf7, 0xf8, 0xf7),
    surface: (0xff, 0xff, 0xff),
    raised: (0xee, 0xf3, 0xf0),
    border: (0xdd, 0xe5, 0xe0),
    text: (0x0b, 0x0f, 0x0c),
    muted: (0x5e, 0x6d, 0x65),
    accent: (0x15, 0x80, 0x3d),
    accent_ink: (0xff, 0xff, 0xff),
    attention: (0x96, 0x3d, 0x05),
    danger: (0xb4, 0x23, 0x18),
};

/// Pure black where the page is, so that an OLED pixel with nothing on it is off; a card is only a little above black and
/// never a coloured grey that lights the panel. The mint is the same as on the green dark page.
pub const BLACK: Palette = Palette {
    background: (0x00, 0x00, 0x00),
    surface: (0, 0, 0),
    raised: (22, 22, 22),
    border: (44, 44, 44),
    text: (242, 242, 242),
    muted: (164, 164, 164),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (12, 12, 12),
    attention: (0xf5, 0xb6, 0x98),
    danger: (0xf0, 0x8a, 0x85),
};

/// Warm paper: a cream page with white cards, for rooms where the cold white of Light is too much. Taken from the warm light of
/// Peersus, with its muted text made dark enough to read.
pub const PAPER: Palette = Palette {
    background: (0xf9, 0xf7, 0xf3),
    surface: (0xfd, 0xfc, 0xfa),
    raised: (0xf1, 0xee, 0xe8),
    border: (0xe0, 0xdc, 0xd3),
    text: (0x1b, 0x23, 0x25),
    muted: (0x5a, 0x62, 0x5f),
    accent: (0x15, 0x80, 0x3d),
    accent_ink: (0xff, 0xff, 0xff),
    attention: (0x8a, 0x45, 0x06),
    danger: (0xb4, 0x23, 0x18),
};

/// A cool light page: blue-grey, for those who want less warmth than Paper and less white than Light. After the light of
/// Catppuccin, with its text made darker to read.
pub const MIST: Palette = Palette {
    background: (0xef, 0xf1, 0xf5),
    surface: (0xfc, 0xfc, 0xfe),
    raised: (0xe4, 0xe7, 0xee),
    border: (0xcc, 0xd0, 0xda),
    text: (0x2b, 0x2e, 0x44),
    muted: (0x55, 0x59, 0x70),
    accent: (0x15, 0x80, 0x3d),
    accent_ink: (0xff, 0xff, 0xff),
    attention: (0x8a, 0x45, 0x06),
    danger: (0xb4, 0x23, 0x18),
};

/// A deep blue night page.
pub const MIDNIGHT: Palette = Palette {
    background: (0x0d, 0x13, 0x22),
    surface: (0x14, 0x1c, 0x30),
    raised: (0x1d, 0x28, 0x42),
    border: (0x2a, 0x37, 0x58),
    text: (0xe6, 0xec, 0xf8),
    muted: (0x95, 0xa4, 0xc6),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
    attention: (0xf2, 0xc8, 0x79),
    danger: (0xf0, 0x8a, 0x85),
};

/// The grey-blue dark of the Nord palette, with its text and muted colours lifted to read on its raised ground.
pub const NORD: Palette = Palette {
    background: (0x2e, 0x34, 0x40),
    surface: (0x36, 0x3d, 0x4b),
    raised: (0x3f, 0x47, 0x58),
    border: (0x4c, 0x56, 0x6a),
    text: (0xee, 0xf1, 0xf6),
    muted: (0xc0, 0xc9, 0xd9),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
    attention: (0xf5, 0xd0, 0x8a),
    danger: (0xff, 0xaa, 0xa5),
};

/// A violet-grey dark page, after the Mocha of Catppuccin.
pub const MOCHA: Palette = Palette {
    background: (0x1e, 0x1e, 0x2e),
    surface: (0x28, 0x28, 0x3a),
    raised: (0x33, 0x34, 0x48),
    border: (0x45, 0x47, 0x5a),
    text: (0xe2, 0xe8, 0xfb),
    muted: (0xb3, 0xba, 0xd2),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
    attention: (0xf9, 0xe2, 0xaf),
    danger: (0xf3, 0x9c, 0xb2),
};

/// A purple-grey dark page, after the Dracula palette, with its muted text lifted to read on its raised ground.
pub const DRACULA: Palette = Palette {
    background: (0x28, 0x2a, 0x36),
    surface: (0x2f, 0x31, 0x42),
    raised: (0x3a, 0x3d, 0x50),
    border: (0x4d, 0x51, 0x6b),
    text: (0xf8, 0xf8, 0xf2),
    muted: (0xc4, 0xca, 0xe6),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
    attention: (0xf1, 0xfa, 0x8c),
    danger: (0xff, 0x9a, 0x9a),
};

/// A warm brown-grey dark page, after Gruvbox: its cream text, its yellow and its red, lifted where they would not read.
pub const GRUVBOX: Palette = Palette {
    background: (0x28, 0x28, 0x28),
    surface: (0x32, 0x30, 0x2f),
    raised: (0x3c, 0x38, 0x36),
    border: (0x50, 0x49, 0x45),
    text: (0xeb, 0xdb, 0xb2),
    muted: (0xc2, 0xb4, 0x9a),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
    attention: (0xfa, 0xbd, 0x2f),
    danger: (0xf9, 0x93, 0x84),
};

/// A dusky purple page, after Rosé Pine, with its muted text and its red lifted to read.
pub const ROSE_PINE: Palette = Palette {
    background: (0x19, 0x17, 0x24),
    surface: (0x1f, 0x1d, 0x2e),
    raised: (0x26, 0x23, 0x3a),
    border: (0x40, 0x3d, 0x52),
    text: (0xe0, 0xde, 0xf4),
    muted: (0xb4, 0xb0, 0xd2),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
    attention: (0xf6, 0xc1, 0x77),
    danger: (0xf0, 0x82, 0x9f),
};

/// The colour of what is active and what is asked for. Each has one tone for a dark page and one for a light page, so that it
/// is seen on either; the words on it are dark or white, whichever reads better.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Accent {
    Mint,
    Sky,
    #[default]
    Amber,
    Violet,
    Rose,
    Coral,
    Custom(Rgb),
}

impl Accent {
    pub const ALL: [Accent; 6] = [
        Accent::Mint,
        Accent::Sky,
        Accent::Amber,
        Accent::Violet,
        Accent::Rose,
        Accent::Coral,
    ];

    /// What is kept on disk; never changes once released.
    pub fn id(self) -> std::borrow::Cow<'static, str> {
        match self {
            Accent::Mint => "mint",
            Accent::Sky => "sky",
            Accent::Amber => "amber",
            Accent::Violet => "violet",
            Accent::Rose => "rose",
            Accent::Coral => "coral",
            Accent::Custom(own) => return themes::write_colour(number(own)).into(),
        }
        .into()
    }

    pub fn name(self) -> Sentence {
        match self {
            Accent::Mint => t!("Mint"),
            Accent::Sky => t!("Sky"),
            Accent::Amber => t!("Amber"),
            Accent::Violet => t!("Violet"),
            Accent::Rose => t!("Rose"),
            Accent::Coral => t!("Coral"),
            Accent::Custom(_) => t!("Custom"),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        if let Some(own) = themes::read_colour(id).or_else(|| of_circle(id)) {
            return Some(Self::Custom(parts(own)));
        }
        Self::ALL.into_iter().find(|choice| choice.id() == id)
    }

    /// The tone for a dark page or for a light one.
    pub fn tone(self, dark: bool) -> Rgb {
        match (self, dark) {
            (Accent::Mint, true) => (0x9d, 0xe7, 0xbd),
            (Accent::Mint, false) => (0x15, 0x80, 0x3d),
            (Accent::Sky, true) => (0x8f, 0xc4, 0xf5),
            (Accent::Sky, false) => (0x1d, 0x6f, 0xb8),
            (Accent::Amber, true) => (0xf0, 0xc7, 0x85),
            (Accent::Amber, false) => (0x8a, 0x5a, 0x00),
            (Accent::Violet, true) => (0xc7, 0xa4, 0xf2),
            (Accent::Violet, false) => (0x6b, 0x3f, 0xb8),
            (Accent::Rose, true) => (0xf5, 0x9a, 0xb8),
            (Accent::Rose, false) => (0xb0, 0x2e, 0x62),
            (Accent::Coral, true) => (0xf4, 0x8a, 0x72),
            (Accent::Coral, false) => (0xb8, 0x40, 0x28),
            (Accent::Custom(own), _) => own,
        }
    }
}

/// An accent as it was kept before: `hsla:` with its hue in degrees, then saturation, lightness and opacity in percent.
fn of_circle(id: &str) -> Option<u32> {
    let fields: Option<Vec<u16>> = (id.strip_prefix("hsla:")?.split(':'))
        .map(|field| field.parse().ok())
        .collect();
    let [h, s, l, a] = *fields?.as_slice() else {
        return None;
    };
    if h >= 360 || s.max(l).max(a) > 100 {
        return None;
    }
    let l = f32::from(l) / 100.;
    let chroma = l.min(1. - l) * f32::from(s) / 100.;
    let channel = |n: f32| {
        let k = (n + f32::from(h) / 30.) % 12.;
        ((l - chroma * (k - 3.).min(9. - k).clamp(-1., 1.)) * 255.).round() as u8
    };
    Some(number((channel(0.), channel(8.), channel(4.))))
}

fn number((r, g, b): Rgb) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}
fn parts(colour: u32) -> Rgb {
    let [_, r, g, b] = colour.to_be_bytes();
    (r, g, b)
}

/// The palette with `accent` in place of its own: the tone for its page, and the words on it.
pub fn with_accent(palette: Palette, dark: bool, accent: Accent) -> Palette {
    // Mint is the accent the palettes were made with, and their own words on it are kept.
    if accent == Accent::Mint {
        return palette;
    }
    let tone = accent.tone(dark);
    Palette {
        accent: tone,
        accent_ink: on_accent(tone),
        ..palette
    }
}

/// What a person chooses to look at: the system's own mode, or one palette whatever the system says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Appearance {
    /// Light when the system is light, black when it is dark.
    System,
    Light,
    /// A cream page.
    Paper,
    /// A cool grey-blue light page.
    Mist,
    /// The deep green page.
    Forest,
    Black,
    /// A deep blue page.
    Midnight,
    /// The grey-blue of the north.
    Nord,
    /// A dark violet-grey page.
    Mocha,
    /// A purple-grey page with bright colours.
    Dracula,
    /// A warm brown page with cream text.
    Gruvbox,
    /// A dusky purple page.
    RosePine,
    #[default]
    Auric,
    Own(Own),
}

/// A page that a person made: its background and its text, and those of the other colours that do not follow from the two.
/// The accent is chosen for every page alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Own {
    pub background: u32,
    pub text: u32,
    pub apart: themes::Apart,
}

impl Own {
    /// This page, to be changed from there.
    fn of(page: &Palette) -> Self {
        let as_named = |name: &str| match name {
            "dim" => Some(page.muted),
            "line" => Some(page.border),
            "hover" => Some(page.surface),
            "on" => Some(page.raised),
            "warn" => Some(page.attention),
            "bad" => Some(page.danger),
            _ => None,
        };
        Self {
            background: number(page.background),
            text: number(page.text),
            apart: themes::FOLLOWING.map(|name| as_named(name).map(number)),
        }
    }

    /// Whether the text can be read on the background. One that cannot is shown in black or white.
    pub fn is_legible(self) -> bool {
        themes::contrast(self.text, self.background) >= LEGIBLE
    }

    fn page(self) -> (Palette, bool) {
        let ground = self.background;
        let text = if self.is_legible() {
            self.text
        } else {
            let on = |text| themes::contrast(text, ground);
            if on(0xffffff) > on(0) { 0xffffff } else { 0 }
        };
        let all = themes::Palette::new([ground, text, text], &self.apart);
        // Quiet, but read on all that it stands on.
        let mut quiet = (0..=10).map(|part| themes::mix(all.dim, text, f64::from(part) / 10.));
        let read = |ink: &u32| {
            let grounds = [ground, all.hover, all.on];
            (grounds.into_iter()).all(|on| themes::contrast(*ink, on) >= LEGIBLE)
        };
        let dark = themes::is_dark(ground);
        let accent = Accent::Mint.tone(dark);
        let page = Palette {
            background: parts(ground),
            surface: parts(all.hover),
            raised: parts(all.on),
            border: parts(all.line),
            text: parts(text),
            muted: parts(quiet.find(read).unwrap_or(text)),
            accent,
            accent_ink: on_accent(accent),
            attention: parts(all.warn),
            danger: parts(all.bad),
        };
        (page, dark)
    }

    fn id(self) -> String {
        let mut id = "own".to_owned();
        for colour in [self.background, self.text] {
            id += &format!(" {}", themes::write_colour(colour));
        }
        for (name, colour) in themes::FOLLOWING.iter().zip(self.apart) {
            if let Some(colour) = colour {
                id += &format!(" {name}={}", themes::write_colour(colour));
            }
        }
        id
    }

    fn from_id(id: &str) -> Option<Self> {
        let mut words = id.split(' ');
        if words.next() != Some("own") {
            return None;
        }
        let mut colour = || themes::read_colour(words.next()?);
        let (background, text) = (colour()?, colour()?);
        let mut apart = themes::Apart::default();
        for word in words {
            let (name, colour) = word.split_once('=')?;
            let at = themes::FOLLOWING.iter().position(|one| *one == name)?;
            apart[at] = Some(themes::read_colour(colour)?);
        }
        Some(Self {
            background,
            text,
            apart,
        })
    }
}

impl Appearance {
    pub const ALL: [Appearance; 13] = [
        Appearance::Auric,
        Appearance::System,
        Appearance::Light,
        Appearance::Paper,
        Appearance::Mist,
        Appearance::Forest,
        Appearance::Black,
        Appearance::Midnight,
        Appearance::Nord,
        Appearance::Mocha,
        Appearance::Dracula,
        Appearance::Gruvbox,
        Appearance::RosePine,
    ];

    /// What is kept on disk; never changes once released.
    pub fn id(self) -> std::borrow::Cow<'static, str> {
        match self {
            Appearance::Own(own) => return own.id().into(),
            Appearance::Auric => "auric",
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Paper => "paper",
            Appearance::Mist => "mist",
            Appearance::Forest => "forest",
            Appearance::Black => "black",
            Appearance::Midnight => "midnight",
            Appearance::Nord => "nord",
            Appearance::Mocha => "mocha",
            Appearance::Dracula => "dracula",
            Appearance::Gruvbox => "gruvbox",
            Appearance::RosePine => "rose-pine",
        }
        .into()
    }

    pub(crate) fn name(self) -> Text<'static> {
        match self {
            Appearance::Auric => plain("Auric"),
            Appearance::System => t!("System").into(),
            Appearance::Light => t!("Light").into(),
            Appearance::Paper => t!("Paper").into(),
            Appearance::Mist => t!("Mist").into(),
            Appearance::Forest => t!("Forest").into(),
            Appearance::Black => t!("Pure Black").into(),
            Appearance::Midnight => t!("Midnight").into(),
            Appearance::Nord => plain("Nord"),
            Appearance::Mocha => plain("Mocha"),
            Appearance::Dracula => plain("Dracula"),
            Appearance::Gruvbox => plain("Gruvbox"),
            Appearance::RosePine => plain("Rosé Pine"),
            Appearance::Own(_) => t!("Your own").into(),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let own = || Own::from_id(id).map(Self::Own);
        let kept = Self::ALL.into_iter().find(|choice| choice.id() == id);
        kept.or_else(own)
    }

    /// The page of a fixed choice, and whether it is a dark one; `None` for the system's own, which depends on the system.
    pub fn page(self) -> Option<(Palette, bool)> {
        match self {
            Appearance::Auric => Some((AURIC, true)),
            Appearance::System => None,
            Appearance::Light => Some((LIGHT, false)),
            Appearance::Paper => Some((PAPER, false)),
            Appearance::Mist => Some((MIST, false)),
            Appearance::Forest => Some((DARK, true)),
            Appearance::Black => Some((BLACK, true)),
            Appearance::Midnight => Some((MIDNIGHT, true)),
            Appearance::Nord => Some((NORD, true)),
            Appearance::Mocha => Some((MOCHA, true)),
            Appearance::Dracula => Some((DRACULA, true)),
            Appearance::Gruvbox => Some((GRUVBOX, true)),
            Appearance::RosePine => Some((ROSE_PINE, true)),
            Appearance::Own(own) => Some(own.page()),
        }
    }

    /// The palette to draw with, and whether it is a dark one (which decides the toolkit's own base theme), given whether
    /// the system is in its dark mode and the accent chosen.
    pub fn resolve(self, system_dark: bool, accent: Accent) -> (Palette, bool) {
        let (page, dark) = self.page().unwrap_or(if system_dark {
            (BLACK, true)
        } else {
            (LIGHT, false)
        });
        (with_accent(page, dark, accent), dark)
    }
}

/// What is read without effort (WCAG AA).
const LEGIBLE: f64 = 4.5;

impl Appearance {
    /// What is seen now, for a page of the person's own that begins there.
    pub fn own(self, system_dark: bool) -> Own {
        match self {
            Self::Own(own) => own,
            chosen => Own::of(&chosen.resolve(system_dark, Accent::Mint).0),
        }
    }
}

/// What is seen, as a text that every application of the family reads.
pub fn written(look: Appearance, system_dark: bool, accent: Accent, name: String) -> String {
    let (page, _) = look.resolve(system_dark, accent);
    let own = look.own(system_dark);
    themes::Theme {
        name,
        base: [own.background, own.text, number(page.accent)],
        apart: own.apart,
    }
    .write()
}

/// The page and the accent of such a text. None if it is none.
pub fn read(text: &str) -> Option<(Own, Accent)> {
    let theme = themes::Theme::read(text)?;
    let [background, text, accent] = theme.base;
    let own = Own {
        background,
        text,
        apart: theme.apart,
    };
    let (accent, dark) = (parts(accent), themes::is_dark(background));
    let known = |one: &Accent| one.tone(dark) == accent;
    let known = Accent::ALL.into_iter().find(known);
    Some((own, known.unwrap_or(Accent::Custom(accent))))
}

/// The colour of what is written on `accent`: dark on a light accent, white on a dark one.
pub(crate) fn on_accent(rgb: (u8, u8, u8)) -> (u8, u8, u8) {
    let light = crate::theme::luminance(rgb);
    if light >= 0.217 {
        (24, 24, 24)
    } else if light > 0.18 {
        (0, 0, 0)
    } else {
        (255, 255, 255)
    }
}

/// How much of `from` shows when it is laid over `to`, as a colour (a tinted background for a banner).
pub fn tint(from: Rgb, to: Rgb, part: f32) -> Rgb {
    let mix = |a: u8, b: u8| (f32::from(b) + (f32::from(a) - f32::from(b)) * part).round() as u8;
    (mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
}

/// Relative luminance for selecting legible text on an arbitrary accent.
pub fn luminance((r, g, b): Rgb) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

#[cfg(test)]
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_is_black_where_the_page_is_so_that_an_oled_pixel_is_off() {
        assert_eq!(BLACK.background, (0, 0, 0));
        for ground in [BLACK.surface, BLACK.raised, BLACK.border] {
            assert!(
                u16::from(ground.0) + u16::from(ground.1) + u16::from(ground.2) < 3 * 0x30,
                "{ground:?} is too bright for black"
            );
        }
    }

    #[test]
    fn the_system_choice_follows_the_system_and_the_others_do_not() {
        let mint = Accent::Mint;
        assert_eq!(Appearance::System.resolve(false, mint), (LIGHT, false));
        assert_eq!(Appearance::System.resolve(true, mint), (BLACK, true));
        for system_dark in [false, true] {
            for choice in Appearance::ALL {
                if let Some((page, dark)) = choice.page() {
                    assert_eq!(choice.resolve(system_dark, mint), (page, dark));
                }
            }
        }
    }

    #[test]
    fn a_choice_is_stored_under_its_id_and_read_back() {
        for choice in Appearance::ALL {
            assert_eq!(Appearance::from_id(&choice.id()), Some(choice));
        }
        assert_eq!(Appearance::from_id("sepia"), None);
        assert_eq!(Appearance::from_id(""), None);
    }

    #[test]
    fn text_is_readable_on_every_surface_it_is_drawn_on_in_every_palette_and_accent() {
        for (name, page, dark) in Appearance::ALL
            .into_iter()
            .filter_map(|choice| choice.page().map(|(page, dark)| (choice.id(), page, dark)))
        {
            for accent in Accent::ALL {
                let palette = with_accent(page, dark, accent);
                for ground in [palette.background, palette.surface, palette.raised] {
                    let what = format!("{name} {}", accent.id());
                    assert!(
                        contrast(palette.text, ground) >= 7.,
                        "{what}: text on {ground:?}"
                    );
                    assert!(
                        contrast(palette.muted, ground) >= 4.5,
                        "{what}: muted text on {ground:?}"
                    );
                    assert!(
                        contrast(palette.accent, ground) >= 3.,
                        "{what}: accent on {ground:?}"
                    );
                    assert!(
                        contrast(palette.danger, ground) >= 4.5,
                        "{what}: danger on {ground:?}"
                    );
                    assert!(
                        contrast(palette.attention, ground) >= 4.5,
                        "{what}: attention on {ground:?}"
                    );
                }
                // Bold 15 px on a button: the AA bar for text, not the stricter one for body copy.
                assert!(
                    contrast(palette.accent_ink, palette.accent) >= 4.5,
                    "{name} {}: text on the accent",
                    accent.id()
                );
            }
        }
    }

    #[test]
    fn explicitly_saved_mint_still_uses_the_original_palette() {
        assert_eq!(with_accent(DARK, true, Accent::Mint).accent, DARK.accent);
        assert_eq!(with_accent(BLACK, true, Accent::Mint).accent, BLACK.accent);
        assert_eq!(with_accent(LIGHT, false, Accent::Mint).accent, LIGHT.accent);
        assert_eq!(with_accent(PAPER, false, Accent::Mint).accent, PAPER.accent);
    }

    #[test]
    fn an_accent_of_ones_own_is_kept_as_it_was_given() {
        let own = Accent::from_id("#e9b872").unwrap();
        assert_eq!(own, Accent::Custom((0xe9, 0xb8, 0x72)));
        assert_eq!(Accent::from_id(&own.id()), Some(own));
        for (page, dark) in [(BLACK, true), (LIGHT, false)] {
            let page = with_accent(page, dark, own);
            assert_eq!(page.accent, (0xe9, 0xb8, 0x72));
            assert!(contrast(page.accent_ink, page.accent) >= 4.5);
        }
        // As an older Athena kept them.
        let before = |id| Accent::from_id(id);
        assert_eq!(before("hsla:240:100:50:100"), before("#0000ff"));
        for invalid in [
            "hsla:360:0:0:0",
            "hsla:0:100:0:101",
            "hsla:0:0:0",
            "hsla:0:0:0:0:1",
            "#12345",
        ] {
            assert_eq!(Accent::from_id(invalid), None);
        }
    }

    #[test]
    fn a_page_of_ones_own_begins_as_the_one_that_was_seen() {
        for begun in Appearance::ALL {
            let own = Appearance::Own(begun.own(true));
            assert_eq!(Appearance::from_id(&own.id()), Some(own));
            for accent in [Accent::Rose, Accent::Custom((1, 2, 3))] {
                let (was, is) = (begun.resolve(true, accent), own.resolve(true, accent));
                assert_eq!(was, is, "{}", begun.id());
            }
        }
    }

    #[test]
    fn whatever_two_colours_somebody_takes_the_words_are_read() {
        let greys = (0..=255u32).step_by(5).map(|n| n << 16 | n << 8 | n);
        let grounds: Vec<u32> = greys.chain([0xff0000, 0x00ff00, 0x0000ff]).collect();
        for &background in &grounds {
            for text in [0x000000, 0x777777, 0xffffff, background] {
                let own = Own {
                    background,
                    text,
                    apart: Default::default(),
                };
                let (page, _) = own.page();
                let read = contrast(page.text, page.background);
                assert!(read >= 4.5, "{text:06x} on {background:06x}: {read}");
                assert_eq!(own.is_legible(), number(page.text) == text);
            }
        }
    }

    #[test]
    fn a_theme_is_the_same_after_somebody_passed_it_on() {
        for look in [Appearance::Auric, Appearance::System, Appearance::Paper] {
            for accent in [Accent::Amber, Accent::Custom((9, 99, 199))] {
                let text = written(look, false, accent, "Mine".to_owned());
                let (own, given) = read(&text).unwrap();
                let (was, is) = (
                    look.resolve(false, accent),
                    Appearance::Own(own).resolve(true, given),
                );
                assert_eq!(was, is, "{}", look.id());
            }
        }
        assert_eq!(read("no theme"), None);
    }

    #[test]
    fn an_accent_is_stored_under_its_id_and_read_back() {
        for choice in Accent::ALL {
            assert_eq!(Accent::from_id(&choice.id()), Some(choice));
        }
        assert_eq!(Accent::from_id("teal"), None);
    }
}
