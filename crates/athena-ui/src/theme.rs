//! Colours. Coral is the default accent. Replace roles on the toolkit's light or dark theme:
//! an empty theme has no entry for any component, and the first button drawn would panic.
use freya::prelude::*;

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
    surface: (0x0b, 0x0b, 0x0b),
    raised: (0x16, 0x16, 0x16),
    border: (0x22, 0x22, 0x22),
    text: (0xee, 0xf4, 0xee),
    muted: (0x9a, 0xa1, 0x9d),
    accent: (0x9d, 0xe7, 0xbd),
    accent_ink: (0x0b, 0x1a, 0x14),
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

/// Hue in degrees, saturation, lightness and opacity in percent. Keep the hue even for neutral greys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Hsla {
    pub h: u16,
    pub s: u8,
    pub l: u8,
    pub a: u8,
}

impl Hsla {
    pub fn rgb(self) -> Rgb {
        let l = f32::from(self.l) / 100.;
        let chroma = l.min(1. - l) * f32::from(self.s) / 100.;
        let channel = |n: f32| {
            let k = (n + f32::from(self.h) / 30.) % 12.;
            ((l - chroma * (k - 3.).min(9. - k).clamp(-1., 1.)) * 255.).round() as u8
        };
        (channel(0.), channel(8.), channel(4.))
    }

    pub fn from_rgb((r, g, b): Rgb) -> Self {
        let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.);
        let high = r.max(g).max(b);
        let low = r.min(g).min(b);
        let l = (high + low) / 2.;
        let delta = high - low;
        let (h, s) = if delta == 0. {
            (0., 0.)
        } else {
            let sector = if high == r {
                (g - b) / delta
            } else if high == g {
                2. + (b - r) / delta
            } else {
                4. + (r - g) / delta
            };
            (sector * 60., delta / (1. - (2. * l - 1.).abs()))
        };
        Self {
            h: h.round().rem_euclid(360.) as u16,
            s: (s * 100.).round() as u8,
            l: (l * 100.).round() as u8,
            a: 100,
        }
    }
}

/// The colour of what is active and what is asked for. Each has one tone for a dark page and one for a light page, so that it
/// is seen on either; the words on it are dark or white, whichever reads better.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Accent {
    Mint,
    Sky,
    Amber,
    Violet,
    Rose,
    #[default]
    Coral,
    Custom(Hsla),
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
            Accent::Custom(Hsla { h, s, l, a }) => return format!("hsla:{h}:{s}:{l}:{a}").into(),
        }
        .into()
    }

    pub fn name(self) -> &'static str {
        match self {
            Accent::Mint => "Mint",
            Accent::Sky => "Sky",
            Accent::Amber => "Amber",
            Accent::Violet => "Violet",
            Accent::Rose => "Rose",
            Accent::Coral => "Coral",
            Accent::Custom(_) => "Custom",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        if let Some(fields) = id.strip_prefix("hsla:") {
            let mut fields = fields.split(':');
            let value = Hsla {
                h: fields.next()?.parse().ok()?,
                s: fields.next()?.parse().ok()?,
                l: fields.next()?.parse().ok()?,
                a: fields.next()?.parse().ok()?,
            };
            return (fields.next().is_none()
                && value.h < 360
                && value.s <= 100
                && value.l <= 100
                && value.a <= 100)
                .then_some(Self::Custom(value));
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
            (Accent::Amber, true) => (0xe8, 0xba, 0x4c),
            (Accent::Amber, false) => (0x8a, 0x5a, 0x00),
            (Accent::Violet, true) => (0xc7, 0xa4, 0xf2),
            (Accent::Violet, false) => (0x6b, 0x3f, 0xb8),
            (Accent::Rose, true) => (0xf5, 0x9a, 0xb8),
            (Accent::Rose, false) => (0xb0, 0x2e, 0x62),
            (Accent::Coral, true) => (0xf4, 0x8a, 0x72),
            (Accent::Coral, false) => (0xb8, 0x40, 0x28),
            (Accent::Custom(value), _) => value.rgb(),
        }
    }
}

/// The palette with `accent` in place of its own: the tone for its page, and the words on it.
pub fn with_accent(palette: Palette, dark: bool, accent: Accent) -> Palette {
    // Mint is the accent the palettes were made with, and their own words on it are kept.
    if accent == Accent::Mint {
        return palette;
    }
    let tone = match accent {
        Accent::Custom(value) => tint(value.rgb(), palette.surface, f32::from(value.a) / 100.),
        _ => accent.tone(dark),
    };
    Palette {
        accent: tone,
        accent_ink: crate::segments::on_accent(tone),
        ..palette
    }
}

/// What a person chooses to look at: the system's own mode, or one palette whatever the system says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Appearance {
    /// Light when the system is light, black when it is dark.
    #[default]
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
}

impl Appearance {
    pub const ALL: [Appearance; 12] = [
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
    pub fn id(self) -> &'static str {
        match self {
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
    }

    pub fn name(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Paper => "Paper",
            Appearance::Mist => "Mist",
            Appearance::Forest => "Forest",
            Appearance::Black => "Black",
            Appearance::Midnight => "Midnight",
            Appearance::Nord => "Nord",
            Appearance::Mocha => "Mocha",
            Appearance::Dracula => "Dracula",
            Appearance::Gruvbox => "Gruvbox",
            Appearance::RosePine => "Rosé Pine",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.id() == id)
    }

    /// The page of a fixed choice, and whether it is a dark one; `None` for the system's own, which depends on the system.
    pub fn page(self) -> Option<(Palette, bool)> {
        match self {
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

fn colour((r, g, b): Rgb) -> Color {
    Color::from_rgb(r, g, b)
}

/// The theme every component of the window is drawn with.
pub fn theme(palette: Palette, dark: bool) -> Theme {
    let mut theme = if dark { dark_theme() } else { light_theme() };
    for (role, rgb) in [
        (ColorRole::Primary, palette.accent),
        (ColorRole::Secondary, palette.raised),
        (ColorRole::Tertiary, palette.raised),
        (ColorRole::Background, palette.background),
        (ColorRole::SurfacePrimary, palette.surface),
        (ColorRole::SurfaceSecondary, palette.raised),
        (ColorRole::SurfaceTertiary, palette.raised),
        (ColorRole::Border, palette.border),
        (ColorRole::TextPrimary, palette.text),
        (ColorRole::TextSecondary, palette.muted),
        (ColorRole::TextInverse, palette.accent_ink),
    ] {
        theme.set_var(role.key(), colour(rgb));
    }
    theme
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
            assert_eq!(Appearance::from_id(choice.id()), Some(choice));
        }
        assert_eq!(Appearance::from_id("sepia"), None);
        assert_eq!(Appearance::from_id(""), None);
    }

    #[test]
    fn text_is_readable_on_every_surface_it_is_drawn_on_in_every_palette_and_accent() {
        for (name, page, dark) in Appearance::ALL.into_iter().filter_map(|choice| {
            choice
                .page()
                .map(|(page, dark)| (choice.name(), page, dark))
        }) {
            for accent in Accent::ALL {
                let palette = with_accent(page, dark, accent);
                for ground in [palette.background, palette.surface, palette.raised] {
                    let what = format!("{name} {}", accent.name());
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
                    accent.name()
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
    fn custom_accents_preserve_all_channels_and_blend_on_the_current_surface() {
        let custom = Accent::from_id("hsla:240:100:50:50").unwrap();
        assert_eq!(custom.tone(true), (0, 0, 255));
        assert_eq!(Accent::from_id(&custom.id()), Some(custom));
        for (page, dark) in [(BLACK, true), (LIGHT, false)] {
            let result = with_accent(page, dark, custom);
            assert_eq!(result.accent, tint((0, 0, 255), page.surface, 0.5));
            assert!(contrast(result.accent_ink, result.accent) >= 4.5);
        }
        for invalid in [
            "hsla:360:0:0:0",
            "hsla:0:100:0:101",
            "hsla:0:0:0",
            "hsla:0:0:0:0:1",
        ] {
            assert_eq!(Accent::from_id(invalid), None);
        }
    }

    #[test]
    fn an_accent_is_stored_under_its_id_and_read_back() {
        for choice in Accent::ALL {
            assert_eq!(Accent::from_id(&choice.id()), Some(choice));
        }
        assert_eq!(Accent::from_id("teal"), None);
    }
}
