use super::*;
use std::{borrow::Cow, cell::RefCell};
use xen::{Align, FontProvider, Label, Picture, Typeface};
use xen_kit::{Button, Theme};

pub(super) struct Assets {
    pub mark: Picture,
    pub hero: Picture,
    /// The face of titles.
    pub serif: Typeface,
    pub icons: Typeface,
    pub symbols: Option<Typeface>,
    pub caption: Picture,
    pub target_dark: Picture,
    pub target_light: Picture,
    fira: std::cell::OnceCell<Option<Typeface>>,
    pub wide: FontProvider,
    system: Option<Typeface>,
    pub custom: Option<Typeface>,
    pub catalog: super::catalog::Catalog,
    pub installed: Option<String>,
    faces: RefCell<Vec<(Arc<[u8]>, Picture)>>,
}
fn picture(data: &[u8]) -> Result<Picture, Sentence> {
    let decoded = image::load_from_memory(data)
        .map_err(Sentence::quoted)?
        .into_rgba8();
    Picture::rgba(decoded.width(), decoded.height(), decoded.into_raw())
        .ok_or(t!("Invalid picture"))
}
fn symbols() -> Option<Typeface> {
    #[cfg(target_os = "linux")]
    let path = String::from_utf8(
        std::process::Command::new("fc-match")
            .args([
                "-f",
                "%{file}",
                "Symbola,DejaVu Sans,Adwaita Sans:charset=21b5",
            ])
            .output()
            .ok()?
            .stdout,
    )
    .ok()?;
    #[cfg(target_os = "windows")]
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts/seguisym.ttf");
    #[cfg(target_os = "android")]
    let path = "/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf";
    #[cfg(target_os = "macos")]
    let path = "/System/Library/Fonts/Apple Symbols.ttf";
    #[cfg(not(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "android",
        target_os = "macos"
    )))]
    let path = "";
    Typeface::new(std::fs::read(path).ok()?).ok()
}
// Reuse a rounded translucent surface instead of allocating it per frame.
fn scrim(shade: u8, alpha: u8) -> Picture {
    let mut pixels = Vec::with_capacity(224 * 68 * 4);
    for y in 0i32..68 {
        for x in 0i32..224 {
            let dx = x - x.clamp(22, 201);
            let dy = y - y.clamp(22, 45);
            pixels.extend_from_slice(&[
                shade,
                shade,
                shade,
                if dx * dx + dy * dy <= 484 { alpha } else { 0 },
            ]);
        }
    }
    Picture::rgba(224, 68, pixels).expect("fixed RGBA dimensions")
}
fn system_font() -> Option<Typeface> {
    #[cfg(target_os = "linux")]
    let path = String::from_utf8(
        std::process::Command::new("fc-match")
            .args(["-f", "%{file}", "monospace"])
            .output()
            .ok()?
            .stdout,
    )
    .ok()?;
    #[cfg(target_os = "android")]
    let path = "/system/fonts/DroidSansMono.ttf";
    #[cfg(target_os = "windows")]
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts/consola.ttf");
    #[cfg(target_os = "macos")]
    let path = "/System/Library/Fonts/Menlo.ttc";
    #[cfg(not(any(
        target_os = "android",
        target_os = "windows",
        target_os = "linux",
        target_os = "macos"
    )))]
    let path = "";
    Typeface::new(std::fs::read(path).ok()?).ok()
}
/// The face of the system for the wide letters of Chinese, Japanese and Korean, which none of the others has.
fn wide_face() -> Option<Typeface> {
    #[cfg(target_os = "android")]
    let (path, index) = ("/system/fonts/NotoSansCJK-Regular.ttc", 0);
    #[cfg(target_os = "linux")]
    let found = std::process::Command::new("fc-match")
        .args(["-f", "%{index} %{file}", "sans:lang=zh-cn:charset=4e2d"])
        .output()
        .ok()?;
    #[cfg(target_os = "linux")]
    let (path, index) = {
        let (index, path) = std::str::from_utf8(&found.stdout).ok()?.split_once(' ')?;
        // Above the lower half stands which of its named styles it is.
        (path, index.parse::<u32>().ok()? & 0xffff)
    };
    #[cfg(target_os = "windows")]
    let (path, index) = (
        std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts/msyh.ttc"),
        0,
    );
    #[cfg(target_os = "macos")]
    let (path, index) = ("/System/Library/Fonts/PingFang.ttc", 0);
    #[cfg(not(any(
        target_os = "android",
        target_os = "linux",
        target_os = "windows",
        target_os = "macos"
    )))]
    let (path, index) = ("", 0);
    Typeface::from_index(std::fs::read(path).ok()?, index).ok()
}
/// Who answers for a letter that no other face has. The face is read when the first wide letter is met: it is large, and
/// most people never see one.
fn wide() -> FontProvider {
    let face = std::sync::OnceLock::new();
    FontProvider::new(move |letter| -> Option<Typeface> {
        let is_wide = unicode_width::UnicodeWidthChar::width(letter) == Some(2);
        is_wide.then(|| face.get_or_init(wide_face).clone())?
    })
}
impl Assets {
    pub fn new() -> Result<Self, Sentence> {
        Ok(Self {
            symbols: symbols(),
            wide: wide(),
            caption: scrim(0, 51),
            target_dark: scrim(36, 204),
            target_light: scrim(232, 204),
            mark: picture(include_bytes!("../../../../assets/app/mark.png"))?,
            hero: picture(include_bytes!("../../../../assets/app/header.webp"))?,
            serif: Typeface::new(
                include_bytes!("../../../../assets/fonts/Newsreader.ttf").as_slice(),
            )
            .map_err(Sentence::quoted)?,
            icons: Typeface::new(
                include_bytes!(
                    "../../../../assets/fonts/JetBrainsMono/JetBrainsMonoNerdFontMono-Regular.ttf"
                )
                .as_slice(),
            )
            .map_err(Sentence::quoted)?,
            fira: Default::default(),
            system: system_font(),
            catalog: Default::default(),
            installed: None,
            custom: None,
            faces: Default::default(),
        })
    }
    pub fn mono(&self, id: &str) -> Option<Typeface> {
        match id {
            "installed" => self
                .installed
                .as_deref()
                .and_then(|name| self.catalog.get(name)),
            "custom" => self.custom.clone(),
            "system" => self.system.clone(),
            "fira" => self
                .fira
                .get_or_init(|| {
                    Typeface::new(
                        include_bytes!(
                            "../../../../assets/fonts/FiraCode/FiraCodeNerdFontMono-Regular.ttf"
                        )
                        .as_slice(),
                    )
                    .ok()
                })
                .clone(),
            _ => Some(self.icons.clone()),
        }
    }
    fn face(&self, f: &Face) -> Option<Picture> {
        let mut cache = self.faces.borrow_mut();
        if let Some((_, p)) = cache
            .iter()
            .find(|(data, _)| Arc::ptr_eq(data, &f.rgba) || **data == *f.rgba)
        {
            return Some(p.clone());
        }
        let p = Self::circle(f.side, f.rgba.to_vec())?;
        if cache.len() >= 32 {
            cache.remove(0);
        }
        cache.push((f.rgba.clone(), p.clone()));
        Some(p)
    }
    pub(super) fn circle(side: u32, mut data: Vec<u8>) -> Option<Picture> {
        let radius = side as f32 * 0.5;
        for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (i % side as usize) as f32 + 0.5 - radius;
            let y = (i / side as usize) as f32 + 0.5 - radius;
            let coverage = (radius + 0.5 - x.hypot(y)).clamp(0., 1.);
            pixel[3] = (pixel[3] as f32 * coverage).round() as u8;
        }
        Picture::rgba(side, side, data)
    }
}
/// `text` in capitals with a space after each: "T H I S   P H O N E". A writing without capitals stays as it is, as its
/// letters may belong together.
fn spread(text: &str) -> String {
    let cased = |c: char| !c.is_alphabetic() || c.is_uppercase() || c.is_lowercase();
    if !text.chars().all(cased) {
        return text.to_owned();
    }
    let word = |word: &str| {
        let letters: Vec<String> = word.to_uppercase().chars().map(String::from).collect();
        letters.join(" ")
    };
    let words: Vec<String> = text.split_whitespace().map(word).collect();
    words.join("   ")
}
#[test]
fn a_heading_is_spread_only_where_letters_stand_apart() {
    assert_eq!(spread("This phone"), "T H I S   P H O N E");
    assert_eq!(spread("Prezentare"), "P R E Z E N T A R E");
    assert_eq!(spread("هذا الهاتف"), "هذا الهاتف");
}
fn rgb((r, g, b): theme::Rgb) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}
#[derive(Clone, Copy)]
pub(super) struct Paint {
    pub bg: u32,
    pub card: u32,
    pub raised: u32,
    pub line: u32,
    pub ink: u32,
    pub muted: u32,
    pub gold: u32,
    pub on: u32,
    pub selected: u32,
    pub danger: u32,
    pub ok: u32,
}
impl Paint {
    fn new(b: &dyn Backend) -> Self {
        Self::resolve(b.appearance(), b.system_dark().unwrap_or(true), b.accent())
    }
    pub fn resolve(appearance: Appearance, system_dark: bool, accent: Accent) -> Self {
        let (p, dark) = appearance.resolve(system_dark, accent);
        Self {
            bg: rgb(p.background),
            card: rgb(p.surface),
            raised: rgb(p.raised),
            line: rgb(p.border),
            ink: rgb(p.text),
            muted: rgb(p.muted),
            gold: rgb(p.accent),
            on: rgb(p.accent_ink),
            selected: rgb(theme::tint(p.accent, p.surface, 0.12)),
            danger: rgb(p.danger),
            ok: if dark { 0x9de7bd } else { 0x167545 },
        }
    }
    /// Of what stands in another application, which has these colours around it.
    #[cfg(target_os = "linux")]
    pub fn among(around: xen::Around) -> Self {
        let parts = |color: u32| {
            let [_, r, g, b] = color.to_be_bytes();
            (r, g, b)
        };
        let ground = parts(around.ground);
        let (page, dark) = match theme::luminance(ground) {
            ..0.18 => (Appearance::Black, true),
            _ => (Appearance::Light, false),
        };
        let over = |color: u32, part| rgb(theme::tint(parts(color), ground, part));
        Self {
            bg: rgb(ground),
            card: over(around.ink, 0.06),
            raised: over(around.ink, 0.1),
            line: over(around.ink, 0.18),
            ink: rgb(parts(around.ink)),
            muted: over(around.ink, 0.65),
            gold: rgb(parts(around.accent)),
            on: rgb(theme::on_accent(parts(around.accent))),
            selected: over(around.accent, 0.3),
            ..Self::resolve(page, dark, Accent::default())
        }
    }
}
pub(super) struct Ui<'a> {
    pub s: &'a mut Scene<u64>,
    pub ids: &'a mut Actions,
    pub app: &'a App,
    pub p: Paint,
    pub area: Rect,
    pub y: f32,
    pub font_anchor: Option<Rect>,
    pub menu: Option<menu::Menu>,
    pub inline: Option<&'a mut (Field, Editor)>,
    /// Where what is said is written down, when this is drawn only to hear it (see [`seek`]).
    pub heard: Option<&'a RefCell<String>>,
}
/// As much of the line `text` as `width` says there is `room` for, and an ellipsis for the rest.
fn ending<'t>(text: &'t str, room: f32, width: impl Fn(&str) -> f32) -> Cow<'t, str> {
    // Where a text ends is not known to a fraction.
    if width(text) <= room + 1. {
        return text.into();
    }
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let shortened = |end: usize| format!("{}\u{2026}", text[..end].trim_end());
    let fit = ends.partition_point(|&end| width(&shortened(end)) <= room);
    shortened(ends.get(fit.saturating_sub(1)).copied().unwrap_or(0)).into()
}

impl<'a> Ui<'a> {
    pub fn new(s: &'a mut Scene<u64>, ids: &'a mut Actions, app: &'a App) -> Self {
        Self {
            s,
            ids,
            app,
            p: Paint::new(app.backend.as_ref()),
            area: Rect::default(),
            y: 0.,
            font_anchor: None,
            menu: None,
            inline: None,
            heard: None,
        }
    }
    pub fn editable_name(&mut self, r: Rect, name: &str, field: Field, size: f32) {
        if let Some((active, editor)) = self.inline.as_deref_mut()
            && *active == field
        {
            editor.paint(self.s, r, size, self.p.ink, self.p.bg, self.p.selected);
            self.s.quad(r.band(r.h - 1., 1.), 0., self.p.gold);
            return;
        }
        if self.s.visible(r).h <= 0. {
            return;
        }
        let id = self.ids.bind(Action::Edit(field, name.to_owned()));
        self.s.control(r, id);
        let hot = self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id);
        self.label(
            r,
            if name.is_empty() {
                t!("This device").into()
            } else {
                plain(name)
            },
            size,
            if hot { self.p.gold } else { self.p.ink },
        );
    }
    pub fn editable_picture(
        &mut self,
        r: Rect,
        face: Option<&Face>,
        fallback: &str,
        pick: Action,
        clear: Action,
    ) {
        if self.s.visible(r).h <= 0. {
            return;
        }
        let id = self.ids.bind(pick);
        self.s.control(r, id);
        if self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id) {
            self.s.quad(
                r.at(-2., -2., r.w + 4., r.h + 4.),
                r.w / 2. + 2.,
                self.p.gold,
            );
        }
        self.avatar(r, face, fallback);
        if face.is_some() {
            let x = r.at(r.w - 15., -7., 22., 22.);
            let id = self.ids.bind(clear.confirm(t!("Remove this picture?")));
            self.s.control(x, id);
            let hot = self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id);
            self.s
                .quad(x, 11., if hot { self.p.danger } else { self.p.line });
            Label::new("×", 17., if hot { self.p.bg } else { self.p.ink })
                .align(Align::Center)
                .paint(self.s, x);
        }
    }
    /// `t` as it is written here. Whatever a page says comes through here, and so is heard by who looks for it.
    pub fn written<'t>(&self, t: &'t Text<'_>) -> std::borrow::Cow<'t, str> {
        let said = t.said_in(self.app.words);
        if let Some(heard) = self.heard {
            let mut heard = heard.borrow_mut();
            // Also in English, which whoever read about Athena may know it by.
            for said in [&said, &t.said_in(Words::ENGLISH)] {
                heard.push_str(said);
                heard.push('\n');
            }
        }
        said
    }
    pub fn say<'t>(&self, t: impl Into<Text<'t>>) -> String {
        self.written(&t.into()).into_owned()
    }
    /// The same where nothing stands before it (see [`Text::begun_in`]).
    pub fn begin<'t>(&self, t: impl Into<Text<'t>>) -> Text<'static> {
        plain(t.into().begun_in(self.app.words))
    }
    /// Places in `r` for buttons with these words. They are of the same width if every word has room in that, or else each
    /// as wide as its words need beside the others: a language may have one long word among short ones.
    pub fn beside(&mut self, r: Rect, gap: f32, titles: &[String]) -> Vec<Rect> {
        const FREE: f32 = 16.;
        let size = 13. * self.s.text_scale;
        let needs = titles
            .iter()
            .map(|title| Label::new(title, size, 0).measure_in(self.s).width + FREE);
        let needs: Vec<f32> = needs.collect();
        let room = r.w - gap * titles.len().saturating_sub(1) as f32;
        let same = room / titles.len().max(1) as f32;
        let scale = room / needs.iter().sum::<f32>().max(1.);
        let alike = needs.iter().all(|wide| *wide <= same);
        let mut x = 0.;
        let place = |wide: f32| {
            let wide = if alike { same } else { wide * scale };
            let place = r.at(x, 0., wide, r.h);
            x += wide + gap;
            place
        };
        needs.into_iter().map(place).collect()
    }
    pub fn row(&mut self, h: f32) -> Rect {
        let r = self.area.band(self.y, h);
        self.y += h;
        r
    }
    /// One line. What has no room ends with an ellipsis.
    pub fn label<'t>(&mut self, r: Rect, t: impl Into<Text<'t>>, size: f32, c: u32) {
        if self.s.visible(r).h > 0. {
            let t = t.into();
            let text = self.written(&t);
            let width = |text: &str| {
                let label = Label::new(text, size, c);
                label.measure_at_height(self.s, r.h).width
            };
            // Asked only of what may be too long: hardly a letter is wider than it is high.
            let wide = text.chars().count() as f32 * size * self.s.text_scale;
            let shown = match wide <= r.w {
                true => text.as_ref().into(),
                false => ending(&text, r.w, width),
            };
            Label::new(&shown, size, c).paint(self.s, r);
        }
    }
    pub fn icon(&mut self, r: Rect, t: &str, c: u32) {
        self.app.assets.icons.paint(
            self.s,
            r.at((r.w - 16.) * 0.5, (r.h - 30.) * 0.5, 26., 32.),
            23.,
            c,
            t,
        );
    }
    pub fn avatar(&mut self, r: Rect, face: Option<&Face>, fallback: &str) {
        if self.s.visible(r).h <= 0. {
            return;
        }
        if let Some(pic) = face.and_then(|f| self.app.assets.face(f)) {
            pic.paint(self.s, r);
        } else {
            self.s.quad(r, r.w.min(r.h) / 2., self.p.selected);
            self.icon(r, fallback, self.p.gold);
        }
    }
    pub fn surface(&mut self, r: Rect, action: Action, fill: u32) -> u64 {
        if self.s.visible(r).h <= 0. {
            return 0;
        }
        let id = self.ids.bind(action);
        let p = self.p;
        let style = Theme {
            control: fill,
            hover: p.raised,
            pressed: p.selected,
            accent: p.gold,
            accent_hover: p.gold,
            accent_pressed: p.ok,
            focus: p.gold,
            disabled: p.raised,
            radius: 8.,
            ..Theme::dark()
        };
        let button = Button::new(id, xen::element(|_: &mut Scene<u64>, _| {}), &style);
        if fill == p.gold {
            button.primary()
        } else {
            button
        }
        .paint(self.s, r);
        id
    }
    pub fn button<'t>(&mut self, r: Rect, t: impl Into<Text<'t>>, a: Action, active: bool) {
        self.button_in(r, t, a, active, None);
    }
    /// The same in a colour of its own, for one that takes something away.
    pub fn button_in<'t>(
        &mut self,
        r: Rect,
        t: impl Into<Text<'t>>,
        a: Action,
        active: bool,
        ink: Option<u32>,
    ) {
        let p = self.p;
        if self.s.visible(r).h <= 0. {
            return;
        }
        let id = self.ids.bind(a);
        self.s.control(r, id);
        let hot = self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id);
        if !self.app.backend.is_computer() {
            let pressed = self.s.feedback.pressed == Some(id);
            let outline = if active || hot || pressed {
                p.gold
            } else {
                ((p.muted & 0xfefefe) >> 1) + ((p.line & 0xfefefe) >> 1)
            };
            self.s.quad(r, 10., outline);
            self.s.quad(
                r.inset(1., 1.),
                9.,
                if pressed || active {
                    p.selected
                } else {
                    p.card
                },
            );
        } else if hot || active {
            self.s.quad(r.at(6., r.h - 2., r.w - 12., 1.), 0., p.gold);
        }
        Label::new(
            &self.written(&t.into()),
            13.,
            ink.unwrap_or(if active || hot { p.gold } else { p.ink }),
        )
        .shrink_to_fit(10.)
        .align(Align::Center)
        .paint(self.s, r.inset(4., 0.));
    }
    pub fn group<'t, const N: usize>(&mut self, options: [(impl Into<Text<'t>>, Action, bool); N]) {
        let r = self.row(48.).inset(0., 4.);
        let options = options.map(|(title, a, on)| (self.say(title), a, on));
        let titles = options.each_ref().map(|(title, ..)| title.clone());
        let places = self.beside(r, 6., &titles);
        for (r, (title, a, on)) in places.into_iter().zip(options) {
            self.button(r, plain(title), a, on);
        }
    }
    pub fn section<'t>(&mut self, t: impl Into<Text<'t>>) {
        self.y += 12.;
        let size = 24. * self.s.text_scale;
        let r = self.row((size * 1.45).max(34.));
        let t = self.say(t);
        self.app.assets.serif.paint(self.s, r, size, self.p.ink, &t);
    }
    pub fn heading<'t>(&mut self, kicker: impl Into<Text<'t>>, title: impl Into<Text<'t>>) {
        let title = &*self.say(title);
        let k = self.row(25.);
        self.s.quad(k.at(0., 12., 26., 1.), 0., self.p.gold);
        let kicker = spread(&self.say(kicker));
        self.label(
            k.at(35., 0., k.w - 35., 25.),
            plain(kicker),
            11.,
            self.p.gold,
        );
        let face = &self.app.assets.serif;
        // With the faces that letters the face of titles does not have come from.
        let wide = face.label(title, 100., 0).measure_in(self.s).width / 100.;
        let size = (if self.area.w < 480. { 39. } else { 52. } * self.s.text_scale)
            .min(self.area.w / wide.max(1.));
        let r = self.row(size * 1.3);
        face.paint(self.s, r, size, self.p.ink, title);
        face.paint(
            self.s,
            r.at(wide * size, 0., 20., r.h),
            size,
            self.p.gold,
            ".",
        );
    }
    pub fn panel(&mut self, r: Rect) {
        self.s.quad(r, 12., self.p.line);
        self.s.quad(r.inset(1., 1.), 11., self.p.card);
    }
    pub fn pair<'t>(&mut self, title: impl Into<Text<'t>>, info: impl Into<Text<'t>>) {
        self.fact(title, info, 45., [self.p.ink, self.p.muted]);
    }
    /// A name and what is known by it, side by side in the two `inks`, each read whole: over as many lines as it needs, in
    /// a row that is `high` when both need one.
    pub fn fact<'t>(
        &mut self,
        name: impl Into<Text<'t>>,
        value: impl Into<Text<'t>>,
        high: f32,
        inks: [u32; 2],
    ) {
        const GAP: f32 = 8.;
        let (name, value) = (name.into(), value.into());
        let said = [self.written(&name), self.written(&value)];
        if self.heard.is_some() {
            return;
        }
        let first = self.area.w * 0.45;
        let places = [(0., first), (first + GAP, self.area.w - first - GAP)];
        let lines = [0, 1].map(|n| self.broken(&said[n], places[n].1.max(20.)));
        let step = 20. * self.s.text_scale;
        let most = lines[0].len().max(lines[1].len());
        let r = self.row(high.max(most as f32 * step + high - 20.));
        for ((lines, (x, wide)), ink) in lines.iter().zip(places).zip(inks) {
            let top = (r.h - lines.len() as f32 * step) / 2.;
            for (n, line) in lines.iter().enumerate() {
                self.label(
                    r.at(x, top + n as f32 * step, wide, step),
                    plain(&**line),
                    14.,
                    ink,
                );
            }
        }
    }
    /// A switch and what it does, over as many lines as that needs: it may be a right that is given.
    pub fn toggle<'t>(&mut self, title: impl Into<Text<'t>>, on: bool, a: Action) {
        let title = title.into();
        let compact = self.area.w < 100.;
        let words = self.written(&title);
        let lines = match compact {
            true => Vec::new(),
            false => self.broken(&words, self.area.w - 82.),
        };
        let step = 20. * self.s.text_scale;
        let r = self
            .row((lines.len() as f32 * step + 20.).max(54.))
            .inset(0., 3.);
        self.surface(r, a, self.p.card);
        let x = if compact {
            (r.w - 44.) / 2.
        } else if self.app.left {
            12.
        } else {
            r.w - 56.
        };
        let switch = r.at(x, (r.h - 24.) / 2., 44., 24.);
        self.s
            .quad(switch, 12., if on { self.p.gold } else { self.p.line });
        let (thumb, moving) = self
            .app
            .switches
            .borrow_mut()
            .entry(match &title {
                Text::Plain(name) => name.to_string(),
                // One switch, whose name says how it stands.
                Text::Sentence(name) if matches!(name.text(), "Host is on" | "Host is off") => {
                    "Host".to_owned()
                }
                Text::Sentence(name) => name.to_string(),
            })
            .or_default()
            .update(
                xen::Motion::Stretch,
                Rect::new(if on { 23. } else { 3. }, 3., 18., 18.),
                self.s.now(),
                self.app.duration(360),
            );
        self.s.quad(
            switch.at(thumb.x, thumb.y, thumb.w, thumb.h),
            9.,
            if on { self.p.on } else { self.p.muted },
        );
        if moving {
            self.s.request_frame_in(Duration::from_millis(16));
        }
        let words = r.at(if self.app.left { 68. } else { 14. }, 0., r.w - 82., r.h);
        let top = (r.h - lines.len() as f32 * step) / 2.;
        for (n, line) in lines.iter().enumerate() {
            self.label(
                words.at(0., top + n as f32 * step, words.w, step),
                plain(&**line),
                14.,
                self.p.ink,
            );
        }
    }
    pub fn text<'t>(&mut self, t: impl Into<Text<'t>>) {
        self.paragraph(t, self.p.muted);
    }
    pub fn paragraph<'t>(&mut self, t: impl Into<Text<'t>>, color: u32) {
        let t = t.into();
        let t = self.written(&t);
        if self.heard.is_some() {
            return;
        }
        for line in self.broken(&t, self.area.w.max(20.)) {
            let r = self.row(21. * self.s.text_scale);
            self.label(r, plain(&*line), 14., color);
        }
        self.y += 5.;
    }

    /// `text` in lines that are no longer than `room`, at the size that texts have. A word that is longer is broken too.
    pub fn broken(&self, text: &str, room: f32) -> Vec<String> {
        let scale = self.s.text_scale;
        let size = 14. * scale;
        let width = |text: &str| Label::new(text, size, 0).measure_in(self.s).width;
        let mut lines = Vec::new();
        let mut line = String::new();
        for paragraph in text.lines() {
            for word in paragraph.split_whitespace() {
                let mut span = word;
                if !line.is_empty() {
                    if width(&line) + 4. * scale + width(word) > room {
                        lines.push(std::mem::take(&mut line));
                    } else {
                        line.push(' ');
                    }
                }
                while width(span) > room {
                    let n = span
                        .char_indices()
                        .skip(1)
                        .take_while(|(i, _)| width(&span[..*i]) <= room)
                        .last()
                        .map_or_else(|| span.chars().next().unwrap().len_utf8(), |(i, _)| i);
                    lines.push(span[..n].to_owned());
                    span = &span[n..];
                }
                line.push_str(span);
            }
            lines.push(std::mem::take(&mut line));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_without_room_ends_with_an_ellipsis_and_one_with_room_stays() {
        let width = |text: &str| text.chars().count() as f32;
        assert_eq!(ending("Studio", 6., width), "Studio");
        assert_eq!(ending("Studio in the attic", 9., width), "Studio i…");
        // Not after a space, and never within a letter.
        assert_eq!(ending("Studio in the attic", 8., width), "Studio…");
        assert_eq!(ending("țțțțț", 3., width), "țț…");
        assert_eq!(ending("Studio", 0., width), "…");
    }

    #[test]
    fn a_wide_letter_is_looked_for_on_every_page() {
        let phone = Arc::new(super::super::tests::PhoneFixture::default());
        let mut app = App::new(phone, None).unwrap();
        for page in [Page::Access, Page::Device, Page::Languages] {
            app.go(page);
            let scene = super::super::tests::frame(&mut app, 800.);
            let asked = scene.font_provider.as_ref().map(FontProvider::id);
            assert_eq!(asked, Some(app.assets.wide.id()), "{page:?}");
        }
    }

    #[test]
    fn a_title_keeps_the_marks_of_its_capitals() {
        let phone = Arc::new(super::super::tests::PhoneFixture::default());
        let app = App::new(phone, None).unwrap();
        // The first line of the picture that has ink in it.
        let first = |title: &str| {
            let mut scene = Scene::<u64>::default();
            scene.reset(Rect::new(0., 0., 120., 80.));
            let place = Rect::new(8., 30., 100., 40.);
            let serif = &app.assets.serif;
            serif.paint(&mut scene, place, 24., 0xffffff, title);
            let mut raster = xen::Raster::new();
            raster.prepare(&scene, 1.);
            let mut pixels = vec![0; 120 * 80];
            raster.software(&mut pixels, 120, 80);
            let inked = |line: &[u32]| line.iter().any(|one| one & 0xffffff != 0);
            pixels.chunks(120).position(inked).unwrap()
        };
        assert!(first("În") + 3 < first("In"));
    }

    #[test]
    fn buttons_in_a_row_are_alike_until_a_word_needs_more_room() {
        let phone = Arc::new(super::super::tests::PhoneFixture::default());
        let app = App::new(phone, None).unwrap();
        let (mut scene, mut ids) = (Scene::default(), Actions::default());
        scene.reset(Rect::new(0., 0., 400., 100.));
        let mut ui = Ui::new(&mut scene, &mut ids, &app);
        let row = Rect::new(10., 0., 312., 40.);
        let places = |ui: &mut Ui<'_>, titles: [&str; 3]| {
            let places = ui.beside(row, 6., &titles.map(str::to_owned));
            assert_eq!(places[0].x, row.x);
            for pair in places.windows(2) {
                assert!((pair[0].x + pair[0].w + 6. - pair[1].x).abs() < 0.01);
            }
            assert!((places[2].x + places[2].w - row.x - row.w).abs() < 0.01);
            places
        };
        assert!(
            places(&mut ui, ["Copy", "Clear", "Follow"])
                .iter()
                .all(|r| r.w == 100.)
        );
        let long = "The history of applications";
        let shared = places(&mut ui, ["Copy", long, "Clear"]);
        let needs = Label::new(long, 13., 0).measure_in(ui.s).width;
        assert!(needs > 100. && shared[1].w > needs + 8.);
    }

    #[test]
    fn a_right_and_a_fact_take_the_lines_they_need_instead_of_being_cut() {
        let phone = Arc::new(super::super::tests::PhoneFixture::default());
        let app = App::new(phone, None).unwrap();
        let high = |wide: f32, draw: fn(&mut Ui<'_>)| {
            let (mut scene, mut ids) = (Scene::default(), Actions::default());
            let area = Rect::new(0., 0., wide, 2000.);
            scene.reset(area);
            let mut ui = Ui {
                area,
                ..Ui::new(&mut scene, &mut ids, &app)
            };
            draw(&mut ui);
            ui.y
        };
        let right: fn(&mut Ui<'_>) = |ui| {
            let right = "Run getprop, dumpsys, df, cat, uname on the device you choose";
            ui.toggle(plain(right), true, Action::Cancel);
        };
        let fact: fn(&mut Ui<'_>) = |ui| {
            let kernel = "Linux 7.4.0-1.cachyos1.fc45.x86_64";
            ui.fact(plain("Kernel"), plain(kernel), 34., [1, 2]);
        };
        for (draw, one_line) in [(right, 54.), (fact, 34.)] {
            assert_eq!(high(1200., draw), one_line);
            assert!(high(330., draw) > one_line);
        }
    }
}
