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
pub(super) fn backend_name(b: Graphics) -> &'static str {
    match b {
        Graphics::Metal => "Metal",
        Graphics::Vulkan => "Vulkan",
        Graphics::OpenGl if cfg!(target_os = "android") => "OpenGL ES",
        Graphics::OpenGl => "OpenGL",
        Graphics::Software => "Software",
    }
}
pub(super) fn renderer_label(choice: Renderer) -> &'static str {
    match choice {
        Renderer::Auto => "Automatic",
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
const FONT_CHOICES: [(&str, &str); 4] = [
    ("jetbrains", "JetBrains Mono"),
    ("fira", "Fira Code"),
    ("system", "System Mono"),
    ("custom", "Custom"),
];
impl Ui<'_> {
    pub fn computer(&mut self) {
        let origin = self.area;
        let top = self.y;
        let wide = origin.w >= 650.;
        let [left, right] = origin.columns(26.);
        if wide {
            self.area = left;
        }
        self.sizes();
        self.host();
        self.notice_history();
        self.requests();
        self.guests(&self.app.backend.devices());
        self.identity();
        self.background();
        self.network();
        let end = self.y;
        if wide {
            self.area = right;
            self.y = top;
        }
        self.appearance();
        self.motion();
        self.y = self.y.max(end);
        self.area = origin;
    }
    pub fn host(&mut self) {
        let b = &self.app.backend;
        let on = b.host_on();
        self.section("Availability");
        self.toggle("Host", on, Action::Host(!on));
        self.text(if on {
            "Paired devices can reach this device."
        } else {
            "New connections are paused."
        });
        if on {
            for address in b.endpoints() {
                self.text(&address);
                self.group([("Copy address", Action::Copy(address), false)]);
            }
        }
        if self.app.page != Page::Connect
            && let Some(code) = b.connect_code()
        {
            self.group([("Copy connect code", Action::Copy(code), false)]);
        }
    }
    pub fn identity(&mut self) {
        let b = &self.app.backend;
        let (name, face) = self
            .app
            .view
            .profile
            .get_or_init(|| (b.profile_name().unwrap_or_default(), b.profile_face()));
        self.section("Identity");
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
        self.text(&identity);
        self.group([("Copy identity",Action::Copy(identity),false),("Reset identity",Action::Reset.confirm("Replace this identity? Existing pairings will stop working and must be made again."),false)]);
    }
    fn graphics(&mut self) {
        let preference = self.app.renderer;
        let status = self.app.renderer_status.as_ref();
        let current = match status {
            None => "Starting…".to_owned(),
            Some(status) => {
                let active = backend_name(status.active);
                let driver = if status.software_adapter {
                    " · CPU"
                } else {
                    ""
                };
                if preference == xen::Renderer::Auto {
                    format!("Auto · {active}{driver}")
                } else if status.failures.is_empty() {
                    format!("{active}{driver}")
                } else {
                    format!("{} → {active}{driver}", renderer_label(preference))
                }
            }
        };
        if self.selector("renderer", "Renderer", &current) {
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
                    NotCompiled => "not included in this build",
                    Surface => "display surface unavailable",
                    Adapter => "no compatible adapter",
                    SoftwareAdapter => "only a CPU driver available",
                    Device => "device initialization failed",
                    Pipeline => "shader pipeline failed",
                    Presentation => "could not present the frame",
                };
                self.text(&format!("{}: {why}", backend_name(backend)));
            }
        }
    }
    pub fn appearance(&mut self) {
        let b = &self.app.backend;
        let current = b.appearance();
        let accent = b.accent();
        if !b.is_computer() {
            self.sizes();
        }
        self.terminal_font();
        self.section("Appearance");
        self.graphics();
        if b.is_computer() {
            let r = self.row(36.);
            let id = self.ids.bind(Action::Nav(Page::Diagnostics));
            self.s.control(r, id);
            self.label(
                r,
                "Local diagnostics  ›",
                13.,
                if self.s.feedback.hovered == Some(id) {
                    self.p.gold
                } else {
                    self.p.muted
                },
            );
        }
        let dark = b.system_dark().unwrap_or(true);
        for chunk in Appearance::ALL.chunks(3) {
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
                xen::Label::new(v.name(), 13., preview.ink)
                    .align(xen::Align::Center)
                    .shrink_to_fit(10.)
                    .paint(self.s, tile.band(43., 27.));
            }
        }
        self.section("Accent");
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
            "Switches on the left",
            self.app.left,
            Action::Preference("switch_side", if self.app.left { "right" } else { "left" }),
        );
    }
    fn terminal_font(&mut self) {
        let app = self.app;
        let assets = &app.assets;
        self.section("Terminal font");
        let choices = FONT_CHOICES;
        let current = choices
            .iter()
            .find(|(id, _)| *id == app.font)
            .map(|(_, name)| *name)
            .or(assets.installed.as_deref())
            .unwrap_or("JetBrains Mono");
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
            face.paint(self.s, title, 17., self.p.gold, current);
        } else {
            self.label(title, current, 16., self.p.gold);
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
            "Ligatures",
            on,
            Action::Preference("terminal.ligatures", if on { "off" } else { "on" }),
        );
    }
    pub fn font_popup(&mut self, anchor: Rect, body: Rect) {
        let app = self.app;
        let assets = &app.assets;
        let choices = FONT_CHOICES;
        let current = choices
            .iter()
            .find(|(id, _)| *id == app.font)
            .map(|(_, name)| *name)
            .or(assets.installed.as_deref())
            .unwrap_or_default();
        let builtins = choices
            .into_iter()
            .filter_map(|(id, name)| assets.mono(id).map(|face| (id, name, face)))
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
                let (name, action, face) =
                    if let Some((id, name, face)) = builtins.get(index).cloned() {
                        (name, Action::Font(id), face)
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
            self.group([("+   Add font…", Action::PickFont, false)]);
        }
    }
    pub(super) fn selector(&mut self, key: &str, title: &str, current: &str) -> bool {
        let open = self.app.expanded.as_deref() == Some(key);
        let r = self.row(50.);
        let id = self.ids.bind(Action::Expand(key.into()));
        self.s.control(r, id);
        let hot =
            open || self.s.feedback.focused == Some(id) || self.s.feedback.hovered == Some(id);
        let width = (r.w * 0.34).min(118.);
        self.label(r.at(0., 0., width, r.h), title, 14., self.p.muted);
        xen::Label::new(current, 14., if hot { self.p.gold } else { self.p.ink })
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
    fn option(&mut self, title: &str, action: Action, selected: bool) {
        let r = self.row(40.);
        let id = self.ids.bind(action);
        self.s.control(r, id);
        let hot = self.s.feedback.focused == Some(id) || self.s.feedback.hovered == Some(id);
        if selected {
            self.icon(r.at(0., 0., 26., 40.), "", self.p.gold);
        }
        xen::Label::new(
            title,
            14.,
            if hot || selected {
                self.p.gold
            } else {
                self.p.ink
            },
        )
        .shrink_to_fit(10.)
        .paint(self.s, r.at(32., 0., r.w - 36., 40.));
    }
    pub fn motion(&mut self) {
        if self.selector("motion", "Motion", self.app.motion.name()) {
            for v in Motion::ALL {
                self.option(v.name(), Action::Motion(v), v == self.app.motion);
            }
        }
    }
    pub fn background(&mut self) {
        let b = &self.app.backend;
        self.section("Background");
        if b.is_computer() {
            let keep = self.app.background;
            self.toggle(
                "Run in the background",
                keep,
                Action::Preference("background", if keep { "off" } else { "on" }),
            );
            self.text("Keep the host and connections running after the last window closes.");
            match &self.app.startup {
                Ok(on) => self.toggle("Start at login", *on, Action::Startup(!on)),
                Err(e) => self.text(e),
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
                self.toggle("Restore wireless debugging", on, Action::Restore);
            }
            if let Some(allowed) = overlay {
                self.toggle("Display over other apps", allowed, Action::Overlay);
            }
            if let Some(use_type) = battery {
                self.text(use_type.words());
                self.group([
                    ("Battery settings", Action::Battery, false),
                    ("Battery manager", Action::BatteryManager, false),
                ]);
            }
            if let Some(duration) = b.held_still() {
                self.text(&held_words(duration));
            }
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
        self.section("Network");
        let choices = NetworkChoices::REACHES
            .into_iter()
            .zip(["Local", "Public", "My relay"]);
        let current = choices
            .clone()
            .find(|(key, _)| *key == n.reach)
            .map_or(n.reach.as_str(), |(_, label)| label);
        if self.selector("reach", "Reach", current) {
            for (reach, t) in choices {
                let a = if reach == NetworkChoices::RELAY && n.relay.is_empty() {
                    Action::Edit(Field::Relay, n.relay.clone())
                } else {
                    Action::Network(NetworkChoices {
                        reach: reach.into(),
                        ..n.clone()
                    })
                };
                self.option(t, a, n.reach == reach);
            }
        }
        if n.reach == NetworkChoices::RELAY {
            self.text(&n.relay);
            self.group([(
                "Edit relay",
                Action::Edit(Field::Relay, n.relay.clone()),
                false,
            )]);
        }
        self.toggle(
            "Discoverable nearby",
            n.discoverable,
            Action::Network(NetworkChoices {
                discoverable: !n.discoverable,
                ..n.clone()
            }),
        );
        if self.selector(
            "listen",
            "Listen on",
            if n.listen.is_empty() {
                "Automatic"
            } else {
                &n.listen
            },
        ) {
            let mut seen = std::collections::HashSet::new();
            for addr in std::iter::once("")
                .chain(n.addresses.iter().map(String::as_str))
                .chain([n.listen.as_str()])
            {
                if seen.insert(addr) {
                    self.option(
                        if addr.is_empty() { "Automatic" } else { addr },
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
        self.text(&format!(
            "Open source · {} · {}",
            about::APPLICATION_LICENCE,
            env!("CARGO_PKG_VERSION")
        ));
        self.text(&about::paragraphs(about::PROJECT_NOTICE));
        if self.app.page != Page::About {
            self.group([("About & support", Action::Nav(Page::About), false)]);
        }
    }
    pub fn risks(&mut self) {
        self.section("Trust & access");
        for t in about::DISCLAIMER {
            self.text(t);
        }
    }
    pub fn credits(&mut self) {
        self.section("Credits");
        for section in about::SECTIONS {
            self.paragraph(section.title, self.p.gold);
            for entry in section.credits {
                let row = self.row(42.);
                self.surface(row, Action::Url(entry.url), self.p.card);
                self.label(
                    row.inset(10., 0.),
                    &format!("{}  ·  {}   ↗", entry.name, entry.licence),
                    14.,
                    self.p.ink,
                );
                self.text(entry.purpose);
            }
        }
    }
    pub fn licences(&mut self) {
        self.section("Licences");
        self.group([("Third-party notices", Action::Nav(Page::Licences), false)]);
    }
    pub fn about(&mut self) {
        if !self.app.backend.is_computer() {
            let row = self.row(38.);
            self.button(
                row.at(0., 0., 124., 36.),
                &format!("‹  {}", self.app.page.name()),
                Action::Back,
                false,
            );
        }
        if self.app.page == Page::Licences {
            self.section(self.app.page.name());
            for t in about::NOTICES {
                self.text(t);
            }
            for (title, words) in about::LICENCES {
                self.section(title);
                self.text(words);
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
