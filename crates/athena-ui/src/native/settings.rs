use super::*;
use xen::{Backend as Graphics, Renderer};
const RENDERERS: &[Renderer] = &[
    Renderer::Auto,
    #[cfg(target_os = "macos")]
    Renderer::Prefer(Graphics::Metal),
    Renderer::Prefer(Graphics::Vulkan),
    Renderer::Prefer(Graphics::OpenGl),
    Renderer::Prefer(Graphics::Software),
];
pub(super) fn renderer_id(choice: Renderer) -> &'static str {
    match choice {
        Renderer::Auto => "auto",
        Renderer::Prefer(b) | Renderer::Exact(b) => match b {
            Graphics::Metal => "metal",
            Graphics::Vulkan => "vulkan",
            Graphics::OpenGl => "opengl",
            Graphics::Software => "software",
        },
    }
}
pub(super) fn renderer_from_id(id: &str) -> Renderer {
    RENDERERS
        .iter()
        .copied()
        .find(|&r| renderer_id(r) == id)
        .unwrap_or_default()
}
pub(super) fn backend_name(b: Graphics) -> Text<'static> {
    match b {
        Graphics::Metal => plain("Metal"),
        Graphics::Vulkan => plain("Vulkan"),
        Graphics::OpenGl if cfg!(target_os = "android") => plain("OpenGL ES"),
        Graphics::OpenGl => plain("OpenGL"),
        Graphics::Software => t!("Software").into(),
    }
}
pub(super) fn renderer_label(choice: Renderer) -> Text<'static> {
    match choice {
        Renderer::Auto => t!("Automatic").into(),
        Renderer::Prefer(b) | Renderer::Exact(b) => backend_name(b),
    }
}
/// What the diagnostics timeline records for the backend that drew the window.
pub(super) fn backend_event(b: Graphics) -> athena_api::diagnostics::Event {
    use athena_api::diagnostics::Event;
    match b {
        Graphics::Metal => Event::Metal,
        Graphics::Vulkan => Event::Vulkan,
        Graphics::OpenGl => Event::OpenGl,
        Graphics::Software => Event::Software,
    }
}
#[test]
fn every_offered_renderer_survives_its_saved_name_and_is_named_in_diagnostics() {
    for &choice in RENDERERS {
        assert_eq!(renderer_from_id(renderer_id(choice)), choice);
    }
    assert_eq!(backend_event(Graphics::Metal).label(), "Metal active");
    // Metal is offered only where it exists; a name saved on a Mac falls back to automatic elsewhere.
    let metal = renderer_from_id("metal");
    if cfg!(target_os = "macos") {
        assert_eq!(metal, Renderer::Prefer(Graphics::Metal));
    } else {
        assert_eq!(metal, Renderer::Auto);
    }
}
/// The terminal fonts beside those that are installed, by what each is kept as.
fn font_choices() -> [(&'static str, Text<'static>); 4] {
    [
        ("jetbrains", plain("JetBrains Mono")),
        ("fira", plain("Fira Code")),
        ("system", t!("System Mono").into()),
        ("custom", t!("Custom").into()),
    ]
}
impl Ui<'_> {
    pub fn problems(&mut self) {
        self.section(t!("When something goes wrong"));
        self.group([(t!("Diagnostics  ›"), Action::Nav(Page::Diagnostics), false)]);
    }
    pub fn host(&mut self) {
        let b = &self.app.backend;
        let on = b.host_on();
        self.section(t!("Availability"));
        self.known_as(t!("Connections, on and off, address, code"));
        self.toggle(t!("Host"), on, Action::Host(!on));
        self.text(if on {
            t!("Paired devices can reach this device.")
        } else {
            t!("New connections are paused.")
        });
        if self.app.page != Page::Connect
            && let Some(code) = b.connect_code()
        {
            self.group([(t!("Copy connect code"), Action::Copy(code), true)]);
        }
        if on {
            for address in b.endpoints() {
                self.text(plain(&address));
                self.group([(t!("Copy address"), Action::Copy(address), false)]);
            }
        }
    }
    pub fn identity(&mut self) {
        let b = &self.app.backend;
        let (name, face) = self
            .app
            .view
            .profile
            .get_or_init(|| (b.profile_name().unwrap_or_default(), b.profile_face()));
        self.section(t!("Identity"));
        self.known_as(t!("Name, picture, avatar, profile, key"));
        let r = self.row(68.);
        self.editable_picture(
            r.at(0., 6., 56., 56.),
            face.as_ref(),
            "",
            Action::Picture,
            Action::ClearPicture,
        );
        self.editable_name(r.at(72., 10., r.w - 72., 46.), name, Field::Name, 17.);
        let identity = b.identity();
        self.text(plain(&identity));
        self.group([
            (t!("Copy identity"), Action::Copy(identity), false),
            (
                t!("Reset identity"),
                Action::Reset.confirm(t!(
                    "Replace this identity? Existing pairings will stop working and must be made again."
                )),
                false,
            ),
        ]);
    }
    pub fn graphics(&mut self) {
        self.section(t!("Graphics card"));
        let preference = self.app.renderer;
        let status = self.app.renderer_status.as_ref();
        let current = match status {
            None => t!("Starting…").into(),
            Some(status) => {
                let mut active = self.say(backend_name(status.active));
                if status.software_adapter {
                    active.push_str(" · CPU");
                }
                if preference == xen::Renderer::Auto {
                    t!("Auto · {renderer}", renderer = active).into()
                } else if status.failures.is_empty() {
                    plain(active)
                } else {
                    let wanted = self.say(renderer_label(preference));
                    plain(format!("{wanted} → {active}"))
                }
            }
        };
        if self.dropdown("renderer", t!("Renderer"), current) {
            for &choice in RENDERERS {
                self.option(
                    renderer_label(choice),
                    Action::Renderer(choice),
                    choice == preference,
                );
            }
        }
        if let Some(status) = status {
            for &(backend, failure) in &status.failures {
                use xen::RendererFailure::*;
                let why = match failure {
                    NotCompiled => t!("not included in this build"),
                    Surface => t!("display surface unavailable"),
                    Adapter => t!("no compatible adapter"),
                    SoftwareAdapter => t!("only a CPU driver available"),
                    Device => t!("device initialization failed"),
                    Pipeline => t!("shader pipeline failed"),
                    Presentation => t!("could not present the frame"),
                };
                let (name, why) = (self.say(backend_name(backend)), self.say(why));
                self.text(plain(format!("{name}: {why}")));
            }
        }
    }
    /// What everything is written in, and which languages are on this device.
    pub fn languages(&mut self) {
        let b = &self.app.backend;
        let languages = self.app.view.languages.get_or_init(|| b.languages());
        let Some(l) = languages else {
            return self.text(t!("There are no languages to choose here."));
        };
        self.section(t!("Written in"));
        self.known_as(t!("Translation, language"));
        let usable = |tag: Option<&str>| LanguageStep::Use(tag.map(str::to_owned));
        let chosen = l.chosen.as_deref();
        self.language(
            t!("Automatic, as this device"),
            plain(l.name_of(&l.shown)),
            usable(None),
            chosen.is_none(),
            None,
        );
        self.language(
            plain("English"),
            t!("Part of Athena"),
            usable(Some("en")),
            chosen == Some("en"),
            None,
        );
        self.section(t!("Languages"));
        if let Some(why) = &l.failed {
            self.paragraph(why, self.p.danger);
        }
        if l.fetching && !l.rows.iter().any(|row| row.coming) {
            self.text(t!("Looking for languages…"));
        } else if l.rows.is_empty() {
            self.text(t!("None yet."));
        }
        for row in &l.rows {
            let mut about = vec![self.say(match (row.added, row.here) {
                (true, _) => t!("Your file"),
                (_, true) => t!("On this device"),
                _ => t!("Not downloaded"),
            })];
            if row.percent < 100 {
                about.push(format!("{}%", row.percent));
            }
            if row.machine {
                about.push(self.say(t!("machine translated")));
            }
            let tag = row.tag.clone();
            let side = match (row.coming, row.here) {
                (true, _) => Some((t!("Fetching…"), None)),
                (_, false) => Some((t!("Download"), Some(LanguageStep::Fetch(tag)))),
                // The one that is shown would come again at once, unless it is a file of the person's.
                _ if row.tag == l.shown && !row.added => None,
                _ => Some((t!("Remove"), Some(LanguageStep::Remove(tag)))),
            };
            self.language(
                plain(&row.name),
                plain(about.join(" · ")),
                usable(Some(&row.tag)),
                chosen == Some(&row.tag),
                side,
            );
        }
        self.group([
            (
                t!("+   Add a file…"),
                Action::Language(LanguageStep::Pick),
                false,
            ),
            (
                t!("Translate Athena  ↗"),
                Action::Url(l.share.clone()),
                false,
            ),
        ]);
    }
    /// A language: a press writes everything in it, and beside it stands what is done about its file.
    fn language<'t>(
        &mut self,
        name: impl Into<Text<'t>>,
        about: impl Into<Text<'t>>,
        choose: LanguageStep,
        chosen: bool,
        side: Option<(Sentence, Option<LanguageStep>)>,
    ) {
        let wide = if side.is_some() { 124. } else { 0. };
        // How it stands is read whole, on as many lines as that takes on a phone.
        let about = self.say(about);
        let lines = self.broken(&about, (self.area.w - wide - 56.).max(20.));
        let row = self.row(42. + 20. * lines.len() as f32).inset(0., 3.);
        let r = row.at(0., 0., row.w - wide, row.h);
        let p = self.p;
        self.surface(
            r,
            Action::Language(choose),
            if chosen { p.selected } else { p.card },
        );
        let ink = if chosen { p.gold } else { p.ink };
        self.label(r.at(14., 6., r.w - 56., 26.), name, 15., ink);
        for (n, line) in lines.iter().enumerate() {
            let place = r.at(14., 31. + 20. * n as f32, r.w - 56., 20.);
            self.label(place, plain(&**line), 12., p.muted);
        }
        if chosen {
            self.icon(r.at(r.w - 40., 0., 28., r.h), "\u{f00c}", p.gold);
        }
        if let Some((title, step)) = side {
            let place = row.at(row.w - wide + 8., (row.h - 46.) / 2., wide - 8., 46.);
            match step {
                Some(step) => self.button(place, title, Action::Language(step), false),
                None => self.label(
                    place.at(12., 0., place.w - 12., place.h),
                    title,
                    13.,
                    p.muted,
                ),
            }
        }
    }
    /// The way to the languages, on a phone.
    pub fn languages_card(&mut self) {
        let b = &self.app.backend;
        let Some(l) = self.app.view.languages.get_or_init(|| b.languages()) else {
            return;
        };
        let shown = l.name_of(&l.shown);
        self.section(t!("Languages"));
        self.text(match &l.chosen {
            None => t!("Automatic · {language}", language = shown).into(),
            Some(_) => plain(shown),
        });
        self.group([(t!("Languages…"), Action::Nav(Page::Languages), false)]);
    }
    /// The way to how everything looks, on a phone.
    pub fn appearance_card(&mut self) {
        self.section(t!("Appearance"));
        let name = self.app.backend.appearance().name();
        self.text(name);
        self.group([(t!("Appearance…"), Action::Nav(Page::Appearance), false)]);
    }
    pub fn themes(&mut self) {
        let b = &self.app.backend;
        let current = b.appearance();
        let accent = b.accent();
        self.section(t!("Theme"));
        self.known_as(t!("Appearance, theme, dark, light, colours"));
        let dark = b.system_dark().unwrap_or(true);
        let own = self.app.own_page();
        let all = [&Appearance::ALL[..], &[Appearance::Own(own)]].concat();
        for chunk in all.chunks(3) {
            let row = self.row(84.).inset(0., 4.);
            for (r, v) in row.columns::<3>(6.).into_iter().zip(chunk) {
                if self.s.visible(r).h <= 0. {
                    continue;
                }
                let preview = controls::Paint::resolve(*v, dark, accent);
                let active = current == *v;
                self.surface(
                    r,
                    Action::Appearance(*v),
                    if active { self.p.gold } else { self.p.line },
                );
                let tile = r.inset(2., 2.);
                self.s.quad(tile, 6., preview.bg);
                let mini = tile.inset(6., 6.).band(0., 36.);
                let side = (mini.w * 0.25).round();
                self.s.quad(mini.at(0., 0., side, 36.), 3., preview.card);
                for i in 0..3 {
                    self.s.quad(
                        mini.at(3., 6. + i as f32 * 10., side - 6., 3.),
                        1.,
                        if i == 0 { preview.gold } else { preview.muted },
                    );
                }
                let main = mini.at(side + 5., 0., mini.w - side - 5., 36.);
                self.s.quad(
                    main.band(3., 4.).at(0., 0., main.w * 0.66, 4.),
                    2.,
                    preview.ink,
                );
                self.s.quad(main.band(12., 23.), 3., preview.raised);
                self.s
                    .quad(main.at(4., 17., main.w * 0.6, 2.), 1., preview.muted);
                self.s
                    .quad(main.at(4., 24., main.w * 0.4, 6.), 2., preview.gold);
                xen::Label::new(&self.say(v.name()), 13., preview.ink)
                    .align(xen::Align::Center)
                    .shrink_to_fit(10.)
                    .paint(self.s, tile.band(43., 27.));
            }
        }
        if matches!(current, Appearance::Own(_)) {
            for (title, shade, colour) in [
                (t!("Background"), Shade::Background, own.background),
                (t!("Text"), Shade::Text, own.text),
            ] {
                self.shade(title, shade, colour);
            }
            if !own.is_legible() {
                self.text(t!(
                    "This text cannot be read on this background, so it is shown in black or white."
                ));
            }
        }
        let name = b.profile_name().unwrap_or_default();
        let text = theme::written(current, dark, accent, name);
        self.group([
            (t!("Copy this theme"), Action::Copy(text), false),
            (
                t!("Paste a theme…"),
                Action::Edit(Field::Theme, String::new()),
                false,
            ),
        ]);
    }
    /// One of the two colours that a page of one's own follows from.
    fn shade(&mut self, title: Sentence, shade: Shade, colour: u32) {
        let written = themes::write_colour(colour);
        let r = self.row(50.);
        let edit = Action::Edit(Field::Page(shade), written.clone());
        let id = self.ids.bind(edit);
        self.s.control(r, id);
        let hot = self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id);
        self.label(r.at(0., 0., r.w - 122., r.h), title, 14., self.p.muted);
        xen::Label::new(&written, 14., if hot { self.p.gold } else { self.p.ink })
            .align(xen::Align::End)
            .paint(self.s, r.at(r.w - 122., 0., 86., r.h));
        let dot = r.at(r.w - 24., 13., 24., 24.);
        self.s.quad(dot, 12., self.p.ink);
        self.s.quad(dot.inset(1., 1.), 11., colour);
        let line = if hot { self.p.gold } else { self.p.line };
        self.s.quad(r.band(49., 1.), 0., line);
    }
    pub fn accents(&mut self) {
        let b = &self.app.backend;
        let current = b.appearance();
        let accent = b.accent();
        let dark = b.system_dark().unwrap_or(true);
        self.section(t!("Accent"));
        self.known_as(t!("Colour, theme"));
        let row = self.row(48.);
        for (i, r) in row.columns::<7>(2.).into_iter().enumerate() {
            let preset = Accent::ALL.get(i).copied();
            let selected = preset.map_or(matches!(accent, Accent::Custom(_)), |v| accent == v);
            let action = preset
                .map(Action::Accent)
                .unwrap_or_else(|| Action::Edit(Field::Accent, format!("#{:06x}", self.p.gold)));
            let id = self.ids.bind(action);
            self.s.control(r, id);
            let d = (r.w - 5.).clamp(16., 32.);
            let dot = r.at((r.w - d) / 2., (r.h - d) / 2., d, d);
            if selected
                || self.s.feedback.hovered == Some(id)
                || self.s.feedback.focused == Some(id)
            {
                self.s.quad(dot, d / 2., self.p.ink);
                self.s.quad(dot.inset(1.5, 1.5), d / 2., self.p.bg);
            }
            let color = preset.map_or(self.p.gold, |v| {
                controls::Paint::resolve(current, dark, v).gold
            });
            self.s.quad(dot.inset(4., 4.), d / 2., color);
            if preset.is_none() {
                xen::Label::new("+", 16., self.p.on)
                    .align(xen::Align::Center)
                    .paint(self.s, dot);
            }
        }
        self.toggle(
            t!("Switches on the left"),
            self.app.left,
            Action::Preference("switch_side", if self.app.left { "right" } else { "left" }),
        );
    }
    pub fn terminal_font(&mut self) {
        let app = self.app;
        let assets = &app.assets;
        self.section(t!("Terminal font"));
        if self.heard.is_some() {
            // They stand in a list of their own, open or not.
            for (_, name) in font_choices() {
                self.written(&name);
            }
        }
        let current = self.font_name();
        let open = app.expanded.as_deref() == Some("fonts");
        let r = self.row(58.).inset(0., 2.);
        let id = self.ids.bind(Action::Expand("fonts".into()));
        self.s.control(r, id);
        self.s.quad(
            r,
            11.,
            if open || self.s.feedback.hovered == Some(id) {
                self.p.gold
            } else {
                self.p.line
            },
        );
        self.s.quad(r.inset(1., 1.), 10., self.p.bg);
        let title = r.at(15., 15., r.w - 56., 28.);
        if let Some(face) = assets.mono(app.font) {
            face.paint(self.s, title, 17., self.p.gold, &current);
        } else {
            self.label(title, plain(current), 16., self.p.gold);
        }
        self.icon(
            r.at(r.w - 38., 6., 30., 42.),
            if open { "" } else { "" },
            self.p.gold,
        );
        if open && self.s.visible(r).h > 0. {
            self.font_anchor = Some(r);
        }
        let on = app.ligatures;
        self.toggle(
            t!("Ligatures"),
            on,
            Action::Preference("terminal.ligatures", if on { "off" } else { "on" }),
        );
    }
    /// What the font of the terminal is called.
    fn font_name(&self) -> String {
        font_choices()
            .into_iter()
            .find(|(id, _)| *id == self.app.font)
            .map(|(_, name)| self.say(name))
            .or_else(|| self.app.assets.installed.clone())
            .unwrap_or_default()
    }
    pub fn font_popup(&mut self, anchor: Rect, body: Rect) {
        let app = self.app;
        let assets = &app.assets;
        let current = self.font_name();
        let builtins = font_choices()
            .into_iter()
            .filter_map(|(id, name)| Some((id, self.say(name), assets.mono(id)?)))
            .collect::<Vec<_>>();
        let count = builtins.len() + assets.catalog.len();
        let extra = if app.backend.fonts().is_some() {
            44.
        } else {
            0.
        };
        let above = anchor.y - body.y - 4.;
        let below = body.y + body.h - anchor.y - anchor.h - 4.;
        let h = (count.min(5) as f32 * 36. + extra).min(above.max(below));
        let reveal = app
            .expanded_at
            .map_or(1., |start| self.s.entrance(start, app.duration(220)));
        let popup = anchor.at(
            0.,
            if below < h {
                -h - 4. + (1. - reveal) * 12.
            } else {
                anchor.h + 4. - (1. - reveal) * 12.
            },
            anchor.w,
            h,
        );
        self.s.quad(popup, 8., self.p.card);
        self.area = popup;
        self.y = 0.;
        let view = self.row((h - extra).max(0.));
        let p = self.p;
        app.font_list
            .borrow_mut()
            .paint(self.s, view, count, 36., 1, |s, index, row| {
                let (name, action, face) = if let Some((id, name, face)) = builtins.get(index) {
                    (name.as_str(), Action::Font(id), face.clone())
                } else {
                    let name = assets.catalog.name(index - builtins.len());
                    let Some(face) = assets.catalog.get(name) else {
                        return;
                    };
                    (name, Action::InstalledFont(name.to_owned()), face)
                };
                let id = self.ids.bind(action);
                s.control(row, id);
                let hot = s.feedback.hovered == Some(id) || s.feedback.focused == Some(id);
                let split = row.w * 0.55;
                xen::Label::new(
                    name,
                    13.,
                    if hot || name == current {
                        p.gold
                    } else {
                        p.ink
                    },
                )
                .shrink_to_fit(10.)
                .paint(s, row.at(8., 0., split - 12., row.h));
                face.clone().ligatures(app.ligatures).paint(
                    s,
                    row.at(split, 9., row.w - split, 24.),
                    14.,
                    p.muted,
                    "Aa 0O 1Il =>",
                );
            });
        if app.backend.fonts().is_some() {
            self.group([(t!("+   Add font…"), Action::PickFont, false)]);
        }
    }
    pub(super) fn selector<'t>(
        &mut self,
        key: &str,
        title: Sentence,
        current: impl Into<Text<'t>>,
    ) -> bool {
        // Who looks for a choice finds what it is chosen in.
        let open = self.app.expanded.as_deref() == Some(key) || self.heard.is_some();
        let r = self.row(50.);
        let id = self.ids.bind(Action::Expand(key.into()));
        self.s.control(r, id);
        let hot =
            open || self.s.feedback.focused == Some(id) || self.s.feedback.hovered == Some(id);
        let width = (r.w * 0.34).min(118.);
        self.label(r.at(0., 0., width, r.h), title, 14., self.p.muted);
        let ink = if hot { self.p.gold } else { self.p.ink };
        xen::Label::new(&self.written(&current.into()), 14., ink)
            .align(xen::Align::End)
            .shrink_to_fit(10.)
            .paint(self.s, r.at(width, 0., r.w - width - 32., r.h));
        self.icon(
            r.at(r.w - 28., 3., 28., 44.),
            if open { "" } else { "" },
            self.p.gold,
        );
        self.s.quad(
            r.band(49., 1.),
            0.,
            if hot { self.p.gold } else { self.p.line },
        );
        open
    }
    /// A [`selector`](Self::selector) whose choices open as a menu over the page: whether to say them now.
    fn dropdown<'t>(&mut self, key: &str, title: Sentence, current: impl Into<Text<'t>>) -> bool {
        let top = self.y;
        let open = self.selector(key, title, current);
        if open {
            let anchor = self.area.band(top, self.y - top);
            self.open_menu(anchor, 288.);
        }
        open
    }
    pub fn motion(&mut self) {
        self.known_as(t!("Animations, effects"));
        if self.dropdown("motion", t!("Motion"), self.app.motion.name()) {
            for v in Motion::ALL {
                self.option(v.name(), Action::Motion(v), v == self.app.motion);
            }
        }
    }
    pub fn background(&mut self) {
        let b = &self.app.backend;
        self.section(t!("Background"));
        self.known_as(t!("Start with the system, boot, battery"));
        if b.is_computer() {
            let keep = self.app.background;
            self.toggle(
                t!("Run in the background"),
                keep,
                Action::Preference("background", if keep { "off" } else { "on" }),
            );
            self.text(t!(
                "Keep the host and connections running after the last window closes."
            ));
            match &self.app.startup {
                Ok(on) => self.toggle(t!("Start at login"), *on, Action::Startup(!on)),
                Err(e) => self.text(self.begin(e)),
            }
            if self.app.desk.as_ref().is_some_and(|desk| desk.announces()) {
                let on = self.app.announced;
                self.toggle(
                    t!("Notifications"),
                    on,
                    Action::Preference("announce", if on { "off" } else { "on" }),
                );
                self.text(t!(
                    "Says on the desktop that a device asks to pair, or that a newer Athena is there, while no window of Athena is in front."
                ));
            }
        } else {
            for f in Flag::ALL {
                let on = b.flag(f);
                self.toggle(f.title(), on, Action::Flag(f, !on));
                self.text(f.help());
            }
            let (restore, overlay, battery) = *self
                .app
                .view
                .background
                .get_or_init(|| (b.wireless_restore(), b.overlay_allowed(), b.battery_use()));
            if let Some(on) = restore {
                self.toggle(t!("Restore wireless debugging"), on, Action::Restore);
            }
            if let Some(allowed) = overlay {
                self.toggle(t!("Display over other apps"), allowed, Action::Overlay);
            }
            if let Some(use_type) = battery {
                self.text(use_type.sentence());
                self.group([
                    (t!("Battery settings"), Action::Battery, false),
                    (t!("Battery manager"), Action::BatteryManager, false),
                ]);
            }
            if let Some(duration) = b.held_still() {
                self.text(held_still(duration));
            }
        }
    }
    /// The terminal in other applications: whether they may ask for it, and the way to those that do.
    pub fn applications(&mut self) {
        let Some(lending) = self.app.desk.as_ref().and_then(|desk| desk.lending()) else {
            return;
        };
        self.section(t!("Other applications"));
        self.toggle(
            t!("Lend the terminal"),
            lending.on,
            Action::Lending(!lending.on),
        );
        self.text(t!("Applications you pair with Athena can show a terminal of this computer in their own window. You are asked each time."));
        if let Some(why) = &lending.failed {
            self.paragraph(why, self.p.danger);
        }
        if lending.on {
            self.group([(t!("Applications…"), Action::Applications, false)]);
        }
    }
    pub fn network(&mut self) {
        let Some(n) = self
            .app
            .view
            .network
            .get_or_init(|| self.app.backend.network())
        else {
            return;
        };
        self.section(t!("Network"));
        self.known_as(t!("Internet, port, address, connection"));
        let choices =
            NetworkChoices::REACHES
                .into_iter()
                .zip([t!("Local"), t!("Public"), t!("My relay")]);
        let current = (choices.clone().find(|(key, _)| *key == n.reach))
            .map_or_else(|| plain(&n.reach), |(_, label)| label.into());
        if self.dropdown("reach", t!("Reach"), current) {
            for (reach, label) in choices {
                let a = if reach == NetworkChoices::RELAY && n.relay.is_empty() {
                    Action::Edit(Field::Relay, n.relay.clone())
                } else {
                    Action::Network(NetworkChoices {
                        reach: reach.into(),
                        ..n.clone()
                    })
                };
                self.option(label, a, n.reach == reach);
            }
        }
        if n.reach == NetworkChoices::RELAY {
            self.text(plain(&n.relay));
            self.group([(
                t!("Edit relay"),
                Action::Edit(Field::Relay, n.relay.clone()),
                false,
            )]);
        }
        self.toggle(
            t!("Discoverable nearby"),
            n.discoverable,
            Action::Network(NetworkChoices {
                discoverable: !n.discoverable,
                ..n.clone()
            }),
        );
        if self.dropdown(
            "listen",
            t!("Listen on"),
            if n.listen.is_empty() {
                t!("Automatic").into()
            } else {
                plain(&n.listen)
            },
        ) {
            let mut seen = std::collections::HashSet::new();
            for addr in std::iter::once("")
                .chain(n.addresses.iter().map(String::as_str))
                .chain([n.listen.as_str()])
            {
                if seen.insert(addr) {
                    self.option(
                        if addr.is_empty() {
                            t!("Automatic").into()
                        } else {
                            plain(addr)
                        },
                        Action::Network(NetworkChoices {
                            listen: addr.into(),
                            ..n.clone()
                        }),
                        addr == n.listen,
                    );
                }
            }
        }
    }
    pub fn about_summary(&mut self) {
        if self.app.page != Page::About {
            let r = self.row(58.);
            self.app.assets.mark.paint(self.s, r.at(0., 12., 32., 32.));
            self.app.assets.serif.paint(
                self.s,
                r.at(41., 18., r.w - 41., 32.),
                18.,
                self.p.gold,
                "A T H E N A",
            );
        }
        let b = &self.app.backend;
        let updates = self.app.view.updates.get_or_init(|| b.updates());
        let version = (updates.as_ref()).map_or(env!("CARGO_PKG_VERSION"), |it| &it.running);
        self.text(t!(
            "Open source · {licence} · {version}",
            licence = about::APPLICATION_LICENCE,
            version = version
        ));
        self.text(plain(about::paragraphs(about::PROJECT_NOTICE)));
        if self.app.page != Page::About {
            self.group([(t!("About & support"), Action::Nav(Page::About), false)]);
        }
    }
    pub fn risks(&mut self) {
        self.section(t!("Trust & access"));
        for text in about::DISCLAIMER {
            self.text(Sentence::titled(text));
        }
    }
    pub fn credits(&mut self) {
        self.section(t!("Credits"));
        for section in about::SECTIONS {
            let title = self.say(Sentence::titled(section.title)).to_uppercase();
            self.paragraph(plain(title), self.p.gold);
            for entry in section.credits {
                let row = self.row(42.);
                self.surface(row, Action::Url(entry.url.to_owned()), self.p.card);
                self.label(
                    row.inset(10., 0.),
                    plain(format!("{}  ·  {}   ↗", entry.name, entry.licence)),
                    14.,
                    self.p.ink,
                );
                self.text(Sentence::titled(entry.purpose));
            }
        }
    }
    pub fn licences(&mut self) {
        self.section(t!("Licences"));
        self.group([(
            t!("Third-party notices"),
            Action::Nav(Page::Licences),
            false,
        )]);
    }
    pub fn about(&mut self) {
        if !self.app.backend.is_computer() {
            let row = self.row(38.);
            self.button(
                row.at(0., 0., 124., 36.),
                plain(format!("‹  {}", self.say(self.app.page.name()))),
                Action::Back,
                false,
            );
        }
        if self.app.page == Page::Licences {
            self.section(self.app.page.name());
            for text in about::NOTICES {
                self.text(Sentence::titled(text));
            }
            for (title, words) in about::LICENCES {
                self.section(plain(*title));
                self.text(plain(*words));
            }
            return;
        }
        self.support();
        self.about_summary();
        self.credits();
        self.risks();
        self.licences();
    }
}
