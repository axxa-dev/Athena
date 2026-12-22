use super::*;
use std::cell::RefCell;
use xen::{Align, Label, Picture, Typeface};
use xen_kit::{Button, Theme};

pub(super) struct Assets {
    pub mark: Picture,
    pub hero: Picture,
    pub serif: Typeface,
    pub icons: Typeface,
    pub symbols: Option<Typeface>,
    pub caption: Picture,
    pub target_dark: Picture,
    pub target_light: Picture,
    fira: std::cell::OnceCell<Option<Typeface>>,
    cjk: std::cell::OnceCell<Option<Typeface>>,
    system: Option<Typeface>,
    pub custom: Option<Typeface>,
    pub catalog: super::catalog::Catalog,
    pub installed: Option<String>,
    faces: RefCell<Vec<(Arc<[u8]>, Picture)>>,
}
fn picture(data: &[u8]) -> Result<Picture, String> {
    let decoded = image::load_from_memory(data)
        .map_err(|e| e.to_string())?
        .into_rgba8();
    Picture::rgba(decoded.width(), decoded.height(), decoded.into_raw())
        .ok_or("Invalid picture".into())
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
impl Assets {
    pub fn terminal_fallback(&self, scene: &mut Scene<u64>) {
        if !scene
            .text
            .chars()
            .any(|ch| unicode_width::UnicodeWidthChar::width(ch) == Some(2))
        {
            return;
        }
        if let Some(face) = self.cjk.get_or_init(|| {
            #[cfg(target_os = "android")]
            let path = "/system/fonts/NotoSansCJK-Regular.ttc";
            #[cfg(target_os = "linux")]
            let path = String::from_utf8(
                std::process::Command::new("fc-match")
                    .args(["-f", "%{file}", "monospace:lang=zh-cn:charset=4e2d"])
                    .output()
                    .ok()?
                    .stdout,
            )
            .ok()?;
            #[cfg(target_os = "windows")]
            let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts/msyh.ttc");
            #[cfg(target_os = "macos")]
            let path = "/System/Library/Fonts/PingFang.ttc";
            #[cfg(not(any(
                target_os = "android",
                target_os = "linux",
                target_os = "windows",
                target_os = "macos"
            )))]
            let path = "";
            Typeface::new(std::fs::read(path).ok()?).ok()
        }) {
            face.fallback(scene);
        }
    }
    pub fn new(backend: &dyn Backend) -> Result<Self, String> {
        Ok(Self {
            symbols: symbols(),
            cjk: Default::default(),
            caption: scrim(0, 51),
            target_dark: scrim(36, 204),
            target_light: scrim(232, 204),
            mark: picture(include_bytes!("../../../../assets/auric-mark.png"))?,
            hero: picture(include_bytes!("../../../../assets/auric-header.webp"))?,
            serif: Typeface::new(
                include_bytes!("../../../../assets/fonts/Newsreader.ttf").as_slice(),
            )?,
            icons: Typeface::new(
                include_bytes!(
                    "../../../../assets/fonts/JetBrainsMono/JetBrainsMonoNerdFontMono-Regular.ttf"
                )
                .as_slice(),
            )?,
            fira: Default::default(),
            system: system_font(),
            catalog: Default::default(),
            installed: None,
            custom: backend
                .fonts()
                .and_then(FontPicker::saved)
                .and_then(|bytes| Typeface::new(bytes).ok()),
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
            if name.is_empty() { "This device" } else { name },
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
            let id = self.ids.bind(clear.confirm("Remove this picture?"));
            self.s.control(x, id);
            let hot = self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id);
            self.s
                .quad(x, 11., if hot { self.p.danger } else { self.p.line });
            Label::new("×", 17., if hot { self.p.bg } else { self.p.ink })
                .align(Align::Center)
                .paint(self.s, x);
        }
    }
    pub fn row(&mut self, h: f32) -> Rect {
        let r = self.area.band(self.y, h);
        self.y += h;
        r
    }
    pub fn label(&mut self, r: Rect, t: &str, size: f32, c: u32) {
        if self.s.visible(r).h > 0. {
            Label::new(t, size, c).paint(self.s, r);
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
    pub fn button(&mut self, r: Rect, t: &str, a: Action, active: bool) {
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
        Label::new(t, 13., if active || hot { p.gold } else { p.ink })
            .shrink_to_fit(10.)
            .align(Align::Center)
            .paint(self.s, r.inset(4., 0.));
    }
    pub fn group<const N: usize>(&mut self, options: [(&str, Action, bool); N]) {
        let r = self.row(48.).inset(0., 4.);
        for (r, (title, a, on)) in r.columns::<N>(6.).into_iter().zip(options) {
            self.button(r, title, a, on);
        }
    }
    pub fn section(&mut self, t: &str) {
        self.y += 12.;
        let size = 24. * self.s.text_scale;
        let r = self.row((size * 1.45).max(34.));
        self.app.assets.serif.paint(self.s, r, size, self.p.ink, t);
    }
    pub fn heading(&mut self, kicker: &str, title: &str) {
        let k = self.row(25.);
        self.s.quad(k.at(0., 12., 26., 1.), 0., self.p.gold);
        self.label(k.at(35., 0., k.w - 35., 25.), kicker, 11., self.p.gold);
        let size = (if self.area.w < 480. { 39. } else { 52. } * self.s.text_scale)
            .min(self.area.w / self.app.assets.serif.width(title, 1.).max(1.));
        let r = self.row(size * 1.3);
        let face = &self.app.assets.serif;
        face.paint(self.s, r, size, self.p.ink, title);
        face.paint(
            self.s,
            r.at(face.width(title, size), 0., 20., r.h),
            size,
            self.p.gold,
            ".",
        );
    }
    pub fn panel(&mut self, r: Rect) {
        self.s.quad(r, 12., self.p.line);
        self.s.quad(r.inset(1., 1.), 11., self.p.card);
    }
    pub fn pair(&mut self, title: &str, info: &str) {
        let r = self.row(45.);
        let [a, b] = r.columns(8.);
        self.label(a, title, 14., self.p.ink);
        self.label(b, info, 13., self.p.muted);
    }
    pub fn toggle(&mut self, title: &'static str, on: bool, a: Action) {
        let r = self.row(54.).inset(0., 3.);
        self.surface(r, a, self.p.card);
        let compact = r.w < 100.;
        let x = if compact {
            (r.w - 44.) / 2.
        } else if self.app.left {
            12.
        } else {
            r.w - 56.
        };
        let switch = r.at(x, 12., 44., 24.);
        self.s
            .quad(switch, 12., if on { self.p.gold } else { self.p.line });
        let (thumb, moving) = self
            .app
            .switches
            .borrow_mut()
            .entry(if matches!(title, "Host is on" | "Host is off") {
                "sidebar host"
            } else {
                title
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
        if compact {
            return;
        }
        Label::new(title, 14., self.p.ink).shrink_to_fit(10.).paint(
            self.s,
            r.at(if self.app.left { 68. } else { 14. }, 0., r.w - 82., 48.),
        );
    }
    pub fn text(&mut self, t: &str) {
        self.paragraph(t, self.p.muted);
    }
    pub fn paragraph(&mut self, t: &str, color: u32) {
        let mut line = String::new();
        let max = self.area.w.max(20.);
        let size = 14. * self.s.text_scale;
        let step = 21. * self.s.text_scale;
        for paragraph in t.lines() {
            for word in paragraph.split_whitespace() {
                let mut span = word;
                if !line.is_empty() {
                    let w = Label::new(&line, size, 0).measure_in(self.s).width
                        + 4. * self.s.text_scale
                        + Label::new(word, size, 0).measure_in(self.s).width;
                    if w > max {
                        let r = self.row(step);
                        self.label(r, &line, 14., color);
                        line.clear();
                    } else {
                        line.push(' ');
                    }
                }
                while Label::new(span, size, 0).measure_in(self.s).width > max {
                    let n = span
                        .char_indices()
                        .skip(1)
                        .take_while(|(i, _)| {
                            Label::new(&span[..*i], size, 0).measure_in(self.s).width <= max
                        })
                        .last()
                        .map_or_else(|| span.chars().next().unwrap().len_utf8(), |(i, _)| i);
                    let r = self.row(step);
                    self.label(r, &span[..n], 14., color);
                    span = &span[n..];
                }
                line.push_str(span);
            }
            let r = self.row(step);
            self.label(r, &line, 14., color);
            line.clear();
        }
        self.y += 5.;
    }
}
