use super::*;
use xen::{Align, Label};
impl App {
    const MOBILE_FOOTER: f32 = 70.;
    pub fn content_bounds(&self, s: &mut Scene<u64>, r: Rect) -> Rect {
        if !self.backend.is_computer() {
            return r.at(0., 54., r.w, (r.h - 54. - Self::MOBILE_FOOTER).max(0.));
        }
        let width = if self.compact { 66. } else { 206. };
        let (rail, moving) = self.rail.borrow_mut().update(
            xen::Motion::Stretch,
            Rect::new(0., width, 0., 0.),
            s.now(),
            self.duration(310),
        );
        if moving {
            s.request_frame_in(Duration::from_millis(16));
        }
        r.at(rail.y, 54., r.w - rail.y, r.h - 54.)
    }
}
impl Ui<'_> {
    pub(super) fn caption_buttons(&mut self, r: Rect) {
        use xen::WindowCommand::*;
        self.app
            .assets
            .caption
            .paint(self.s, r.at(r.w - 122., 10., 112., 34.));
        for (i, cmd) in [Minimize, ToggleMaximize, Close].into_iter().enumerate() {
            let cell = r.at(r.w - 122. + i as f32 * 38., 7., 36., 40.);
            let id = self.ids.bind(Action::Window(cmd));
            self.s.control(cell, id);
            let feedback = self.s.feedback;
            if feedback.focused == Some(id)
                || feedback.hovered == Some(id)
                || feedback.pressed == Some(id)
            {
                self.s.quad(
                    cell,
                    8.,
                    if feedback.focused == Some(id) {
                        self.p.gold
                    } else {
                        self.p.raised
                    },
                );
                if feedback.focused == Some(id) {
                    self.s.quad(cell.inset(2., 2.), 6., self.p.bg);
                }
            }
            let hot = feedback.hovered == Some(id)
                || feedback.focused == Some(id)
                || feedback.pressed == Some(id);
            let ink = if hot {
                if cmd == Close {
                    self.p.danger
                } else {
                    self.p.ink
                }
            } else {
                0xffffff
            };
            // A narrow dark keyline keeps white strokes legible on a bright hero.
            for (grow, color) in [(1., 0x161616), (0., ink)] {
                let mut stroke = |x: f32, y: f32, w: f32, h: f32| {
                    self.s.quad(
                        cell.at(x - grow, y - grow, w + 2. * grow, h + 2. * grow),
                        grow,
                        color,
                    )
                };
                match cmd {
                    Minimize => stroke(13., 20., 10., 1.5),
                    ToggleMaximize => {
                        for d in [13., 22.] {
                            stroke(d, 15., 1.5, 10.5);
                            stroke(13., d + 2., 10.5, 1.5);
                        }
                    }
                    Close => {
                        for n in 0..10 {
                            let x = n as f32;
                            for y in [x, 9. - x] {
                                stroke(13. + x, 15. + y, 1.5, 1.5);
                            }
                        }
                    }
                    // Only the three caption buttons above are drawn; the engine's other commands are not.
                    _ => {}
                }
            }
        }
    }
    pub fn window(
        &mut self,
        r: Rect,
        mut body: Rect,
        marker: &mut xen_kit::motion::Marker,
        field: &mut Option<(Field, Editor)>,
    ) -> (f32, f32) {
        let app = self.app;
        let p = self.p;
        let desktop = app.backend.is_computer();
        self.s.quad(r, 0., p.bg);
        if let Some((prompt, _)) = &app.confirm {
            let w = (r.w - 36.).min(430.);
            let bounds = r.at((r.w - w) * 0.5, (r.h - 230.) * 0.5, w, 230.);
            self.panel(bounds);
            self.area = bounds.inset(20., 12.);
            self.section(t!("Confirm"));
            self.paragraph(prompt, p.ink);
            self.y = 148.;
            self.group([
                (t!("Cancel"), Action::Cancel, false),
                (t!("Confirm"), Action::Accept, true),
            ]);
            self.s.on_key(Key::Back, self.ids.bind(Action::Cancel));
            return (0., 0.);
        }
        if app.overlay {
            let close = self.ids.bind(Action::Back);
            self.s.hit(r, close);
            self.s.on_key(Key::Back, close);
            let panel = r.at(0., 0., r.w.min(236.), r.h);
            self.s.quad(panel, 0., p.card);
            self.area = panel.inset(12., 16.);
            self.y = 0.;
            self.group([(plain("A T H E N A     ‹"), Action::Fold, false)]);
            self.y += 14.;
            for &page in app.pages() {
                self.group([(page.name(), Action::Nav(page), page == app.page)]);
            }
            let on = app.backend.host_on();
            self.toggle(t!("Host"), on, Action::Host(!on));
            return (0., 0.);
        }
        let can_back = !desktop
            || field.is_some()
            || app.expanded.is_some()
            || !matches!(app.page, Page::Devices | Page::Connect);
        if can_back {
            self.s.on_key(Key::Back, self.ids.bind(Action::Back));
        }
        let side = body.x - r.x;
        let foot = if desktop { 0. } else { App::MOBILE_FOOTER };
        let header = r.band(0., 54.);
        // The caption is an input region, not a third painted panel.
        if desktop {
            self.s.quad(r.at(0., 0., side, r.h), 0., p.card);
            self.s.quad(r.at(side - 1., 0., 1., r.h), 0., p.line);
        }
        if matches!(app.page, Page::Devices | Page::Connect) {
            let pane = r.at(side, 0., r.w - side, r.h - foot);
            let (iw, ih) = app.assets.hero.size();
            let aspect = iw as f32 / ih as f32;
            let height: f32 = if pane.w < 530. { 263. } else { 300. };
            let w = (pane.w * 0.86).min(660.).max(height * 0.85 * aspect);
            let h = w / aspect;
            self.s.clip(pane.band(0., height.min(pane.h)), |s| {
                app.assets.hero.paint(
                    s,
                    pane.at(pane.w - w, (height - h) * 0.45 - app.offset, w, h),
                );
            });
        }
        if desktop {
            self.surface(header.at(7., 6., side - 14., 42.), Action::Fold, p.card);
        }
        let toolbar = !desktop && app.page == Page::Terminal && app.live.is_some();
        if toolbar {
            let back = header.at(4., 5., 44., 44.);
            self.s.control(back, self.ids.bind(Action::Back));
            self.icon(back, "", p.gold);
        } else {
            app.assets.mark.paint(self.s, header.at(16., 10., 33., 33.));
        }
        if (!desktop && app.page != Page::Terminal) || side > 90. {
            app.assets.serif.paint(
                self.s,
                header.at(
                    if desktop { 58. } else { 54. },
                    19.,
                    if desktop {
                        (side - 90.).min(112.)
                    } else {
                        112.
                    },
                    27.,
                ),
                17.,
                p.ink,
                "A T H E N A",
            );
        }
        if desktop {
            for n in 0..6 {
                let delta = n as f32;
                let x = if app.compact {
                    side - 9. - delta
                } else {
                    side - 22. + delta
                };
                for y in [27. - delta, 27. + delta] {
                    self.s.quad(header.at(x, y, 1.15, 1.15), 0., p.ink);
                }
            }
        } else if app.page == Page::Terminal
            && let Some(live) = &app.live
        {
            if live.running() {
                self.button(
                    header.at(r.w - 103., 6., 96., 42.),
                    if live.active(TermKey::Compose) {
                        t!("stdin")
                    } else {
                        t!("Editor")
                    },
                    Action::Terminal(TermKey::Compose),
                    false,
                );
            }
        } else {
            let on = app.backend.host_on();
            let title = self.say(if on {
                t!("Host is on")
            } else {
                t!("Host is off")
            });
            // As wide as its words need in any language, up to the name beside it.
            let words = Label::new(&title, 13., 0).measure_in(self.s).width * self.s.text_scale;
            let wide = (words + 28.).min(r.w - 186.).max(108.);
            self.button(
                header.at(r.w - wide - 14., 7., wide, 40.),
                plain(title),
                Action::Host(!on),
                on,
            );
        }
        let pages = app.pages();
        let nav = if desktop {
            r.at(0., 54., side, r.h - 54.)
        } else {
            r.band(r.h - foot, foot)
        };
        if !desktop && !toolbar {
            self.s.quad(nav, 0., p.card);
        }
        let active = match app.page {
            Page::About | Page::Licences if desktop => Page::About,
            Page::About | Page::Licences => Page::Device,
            Page::Terminal if !desktop => Page::Activity,
            Page::Diagnostics if desktop => Page::Computer,
            #[cfg(not(target_os = "android"))]
            Page::Shortcuts => Page::Computer,
            Page::Diagnostics => Page::Activity,
            Page::Extensions | Page::Extension | Page::Opened if desktop => Page::Extensions,
            Page::Extensions
            | Page::Extension
            | Page::Opened
            | Page::Permissions
            | Page::Appearance
            | Page::Languages
                if !desktop =>
            {
                Page::Device
            }
            _ => app.page,
        };
        let mut target = Rect::default();
        for (i, &page) in pages.iter().enumerate().filter(|_| !toolbar) {
            let cell = if desktop {
                let step = ((nav.h - 172.) / pages.len() as f32).clamp(39., 54.);
                nav.at(8., 8. + i as f32 * step, side - 16., (step - 4.).min(48.))
            } else {
                nav.columns::<4>(0.)[i].inset(3., 4.)
            };
            let selected = page == active;
            self.surface(
                cell,
                Action::Nav(page),
                if selected { p.selected } else { p.card },
            );
            let ink = if selected { p.gold } else { p.muted };
            if desktop {
                self.icon(cell.at(5., (cell.h - 42.) / 2., 40., 42.), page.icon(), ink);
                if side > 100. {
                    self.label(
                        cell.at(48., 0., cell.w - 48., cell.h),
                        page.name(),
                        15.,
                        ink,
                    );
                }
                if selected {
                    target = cell.at(0., (cell.h - 24.) / 2., 3., 24.);
                }
            } else {
                self.icon(cell.band(4., 30.), page.icon(), ink);
                Label::new(&self.say(page.name()), 11., ink)
                    .align(Align::Center)
                    .paint(self.s, cell.band(33., 24.));
                if selected {
                    target = cell.at(cell.w * 0.25, 0., cell.w * 0.5, 2.);
                }
            }
        }
        if desktop {
            let about = nav.at(8., nav.h - 108., side - 16., 44.);
            let selected = active == Page::About;
            self.surface(
                about,
                Action::Nav(Page::About),
                if selected { p.selected } else { p.card },
            );
            let ink = if selected { p.gold } else { p.muted };
            self.icon(about.at(5., 1., 40., 42.), "", ink);
            if side > 100. {
                self.label(about.at(48., 0., about.w - 48., 44.), t!("About"), 15., ink);
            }
            if selected {
                target = about.at(0., 10., 3., 24.);
            }
        }
        if !toolbar {
            // Moving the footer when the IME opens must not animate a page change.
            target.x -= nav.x;
            target.y -= nav.y;
            marker.paint(
                self.s,
                nav,
                target,
                xen_kit::motion::Brush {
                    ink: p.gold,
                    radius: target.w.min(target.h) * 0.5,
                },
                &xen_kit::motion::Slime::DEFAULT,
                app.reduced_motion(),
            );
        }
        if desktop {
            self.area = nav.inset(8., 0.);
            self.y = nav.h - 164.;
            let on = app.backend.host_on();
            self.toggle(
                if on {
                    t!("Host is on")
                } else {
                    t!("Host is off")
                },
                on,
                Action::Host(!on),
            );
            let profile = nav.at(10., nav.h - 60., side - 20., 54.);
            self.surface(profile, Action::Nav(Page::Computer), p.card);
            self.avatar(
                profile.at(5., 8., 38., 38.),
                app.backend.profile_face().as_ref(),
                "",
            );
            if side > 110. {
                self.label(
                    profile.at(54., 3., profile.w - 56., 25.),
                    plain(app.backend.profile_name().unwrap_or_default()),
                    14.,
                    p.ink,
                );
                self.label(
                    profile.at(54., 25., profile.w - 56., 22.),
                    t!("This computer"),
                    12.,
                    p.muted,
                );
            }
        }
        let pane = r.at(side, 0., r.w - side, r.h - foot);
        let pad: f32 = if body.w < 530. { 16. } else { 34. };
        let inset = pad.max((body.w - 1050.) * 0.5);
        if desktop
            && matches!(
                app.page,
                Page::Computer | Page::About | Page::Appearance | Page::Languages
            )
        {
            let title = &*self.say(app.page.name());
            let width = (body.w - inset - 126.).max(0.);
            let size = (27. * self.s.text_scale)
                .min(32.)
                .min(width / app.assets.serif.width(title, 1.).max(1.));
            app.assets.serif.paint(
                self.s,
                // The middle of its capitals on the line of the buttons beside it.
                header.at(side + inset, 27. - size * 0.385, width, 47.),
                size,
                p.ink,
                title,
            );
        }
        if let Some((kind, editor)) = field
            && !matches!(
                kind,
                Field::Name
                    | Field::Rename(_)
                    | Field::Settings
                    | Field::LogSearch
                    | Field::Extension(_)
            )
            && (desktop || *kind != Field::Search)
        {
            let prompts = if *kind == Field::Command {
                app.suggestions(editor.text())
            } else {
                vec![]
            };
            let command = *kind == Field::Command;
            // Where the window is narrow, what is asked for stands over the line it is written on: beside it, it was cut.
            let over = if command || body.w >= 530. {
                0.
            } else {
                4. + 18. * self.s.text_scale
            };
            let h = over + if prompts.is_empty() { 48. } else { 84. };
            let panel = body.band(body.h - h, h);
            body.h -= h;
            self.s.quad(panel, 0., p.card);
            let inner = panel.inset(12., 0.);
            let title = match kind {
                Field::Command => plain("›"),
                Field::Search => t!("Search access").into(),
                Field::Name => t!("Display name").into(),
                Field::Rename(_) => t!("Device name").into(),
                Field::Add => t!("Connect code").into(),
                Field::Relay => t!("Relay URL").into(),
                Field::Accent => t!("Accent · #RRGGBB").into(),
                Field::Page(Shade::Background) => t!("Background · #RRGGBB").into(),
                Field::Page(Shade::Text) => t!("Text · #RRGGBB").into(),
                Field::Theme => t!("Theme").into(),
                // Written in its place on the page.
                Field::Settings | Field::LogSearch | Field::Extension(_) => {
                    t!("Search the log").into()
                }
            };
            let lead = if command {
                22.
            } else if over > 0. {
                0.
            } else {
                (inner.w * 0.3).min(190.)
            };
            if over > 0. {
                self.label(
                    inner.at(8., 4., inner.w - 8., over - 4.),
                    title,
                    12.,
                    p.gold,
                );
            } else {
                self.label(inner.at(0., 0., lead, 46.), title, 14., p.gold);
            }
            let inner = inner.at(0., over, inner.w, inner.h - over);
            let input = inner.at(lead, 0., inner.w - lead - 80., 46.);
            self.s.quad(input.band(44., 1.), 0., p.gold);
            if *kind == Field::Command {
                editor.typeface = app
                    .assets
                    .mono(app.font)
                    .map(|font| font.ligatures(app.ligatures));
            }
            let font_scale = if command {
                app.sizes.terminal(self.s.ui_scale)
            } else {
                self.s.text_scale
            };
            editor.paint(
                self.s,
                input.inset(8., 3.),
                (16. * font_scale).min(28.),
                p.ink,
                p.bg,
                p.selected,
            );
            self.button(
                inner.at(inner.w - 80., 0., 40., 46.),
                plain("↵"),
                Action::Submit,
                false,
            );
            self.button(
                inner.at(inner.w - 40., 0., 40., 46.),
                plain("×"),
                Action::CloseField,
                false,
            );
            for (r, cmd) in inner
                .band(46., 36.)
                .columns::<2>(6.)
                .into_iter()
                .zip(prompts)
            {
                self.button(r, plain(&*cmd), Action::Suggest(cmd.clone()), false);
            }
        } else if desktop && app.page == Page::Terminal && (app.commands || app.live.is_none()) {
            let entry = body.band(body.h - 62., 52.).inset(inset, 0.);
            body.h -= 66.;
            self.surface(entry, Action::Edit(Field::Command, String::new()), p.card);
            self.label(entry.inset(14., 0.), t!("›   Enter command…"), 15., p.gold);
            self.s.on_key(
                Key::Enter,
                self.ids.bind(Action::Edit(Field::Command, String::new())),
            );
        } else if app.arranging && matches!(app.page, Page::Connect | Page::Device) {
            // Outside the scroll view: Done and Reset stay in reach from the last card too.
            let bar = body.band(body.h - 64., 64.);
            body.h -= 64.;
            self.s.quad(bar, 0., p.card);
            self.s.quad(bar.band(0., 1.), 0., p.line);
            let inner = bar.inset(inset.max(12.), 10.);
            self.label(
                inner.at(0., 0., (inner.w - 196.).max(0.), inner.h),
                t!("Hold and drag to reorder"),
                14.,
                p.muted,
            );
            self.button(
                inner.at(inner.w - 190., 0., 88., inner.h),
                t!("Reset"),
                Action::ResetLayout.confirm(t!("Put every card back where it was?")),
                false,
            );
            self.button(
                inner.at(inner.w - 96., 0., 96., inner.h),
                t!("Done"),
                Action::DoneArranging,
                true,
            );
        }
        app.picker_slot.set(None);
        // In the header bar only when title, device and tabs fit on its one row.
        if app.page == Page::Console && body.w - inset - 138. >= 480. {
            self.area = r.at(side + inset, 6., body.w - inset - 138., 42.);
            self.y = 0.;
            self.console_header();
        } else if app.page == Page::Console && body.h >= 118. {
            self.area = body.inset(inset, 0.);
            self.y = 0.;
            self.console_header();
            body = body.at(0., self.y, body.w, body.h - self.y);
        }
        if app.page == Page::Terminal
            && !app.commands
            && let Some(live) = &app.live
        {
            if desktop && body.w >= 510. {
                self.button(
                    header.at(side + 12., 6., 90., 42.),
                    t!("Compose"),
                    Action::Terminal(TermKey::Compose),
                    live.active(TermKey::Compose),
                );
            } else if toolbar {
                self.terminal_toolbar(live, nav);
                if live.input_visible() && !app.default_shell {
                    let width = (body.w - 12.).min(500.);
                    let input_height =
                        self.mobile_input(live, body.at((body.w - width) * 0.5, 0., width, body.h));
                    body.h = (body.h - input_height).max(0.);
                }
                if !live.active(TermKey::Keyboard) {
                    self.s.hit(body, self.ids.bind(Action::PlainInput));
                }
            }
            self.s.on_scroll(body, 0);
            self.live_screen(live, body.inset(12., 2.), app.focused || !desktop);
            if toolbar && live.active(TermKey::Pad) {
                self.terminal_pad(live, body);
            }
            self.notices(body);
            self.target_picker(pane, r);
            return (body.h, body.h);
        }
        self.s.on_scroll(body, 0);
        let slide = app.entered.map_or(0., |start| {
            (1. - self.s.entrance(start, app.duration(310))) * 32.
        });
        let area = body
            .inset(inset, 0.)
            .at(0., slide, body.w - 2. * inset, body.h);
        let mut height = 0.;
        let mut menu = None;
        self.s.clip(body, |s| {
            let mut u = Ui {
                s,
                app,
                ids: self.ids,
                p,
                area,
                inline: field.as_mut(),
                heard: None,
                font_anchor: None,
                menu: None,
                y: match app.page {
                    Page::Computer | Page::About => 0.,
                    Page::Appearance | Page::Languages if desktop => 0.,
                    Page::Console | Page::Terminal => 6.,
                    _ => 18.,
                } - app.offset,
            };
            let from = match app.page {
                Page::Licences => Some(Page::About),
                Page::Extension => Some(Page::Extensions),
                Page::Diagnostics => Some(Page::Computer),
                #[cfg(not(target_os = "android"))]
                Page::Shortcuts => Some(Page::Computer),
                _ => None,
            };
            if let Some(page) = from.filter(|_| desktop) {
                let back = u.row(36.);
                u.button(
                    back.at(0., 0., 106., 32.),
                    plain(format!("‹  {}", u.say(page.name()))),
                    Action::Back,
                    false,
                );
            }
            match app.page {
                Page::Devices => u.devices(),
                Page::Computer => u.computer(),
                Page::Terminal => u.terminal(),
                Page::Console => u.console(),
                Page::Connect | Page::Device => u.phone(),
                Page::Access => u.access(),
                Page::Diagnostics if desktop => u.diagnostics(),
                Page::Activity | Page::Diagnostics => u.activity(),
                Page::About | Page::Licences => u.about(),
                #[cfg(not(target_os = "android"))]
                Page::Shortcuts => u.shortcuts(),
                Page::Extensions => u.extensions(),
                Page::Extension => u.extension(),
                Page::Opened => u.opened(),
                Page::Permissions => u.permissions(),
                Page::Appearance => u.appearance(),
                Page::Languages => u.languages_page(),
            }
            // Cancel subpixel accumulation from layout starting at -offset. A stationary
            // thumb at the end must not schedule corrective frames on every redraw.
            height = (u.y + app.offset + 24.).round();
            if let Some(anchor) = u.font_anchor {
                u.font_popup(anchor, body);
            }
            menu = u.menu.take();
        });
        if height > body.h && body.h > 24. {
            let h = (body.h * body.h / height).max(22.);
            let z = self.s.ui_scale;
            let id = self.ids.bind(Action::Scrollbar {
                top: (body.y * z).round() as i32,
                height: (body.h * z).round() as i32,
                thumb: (h * z).round() as i32,
            });
            // Leave the outer five logical pixels to native window resizing.
            let edge = if desktop { 6. } else { 1. };
            let track = body.at(body.w - edge - 14., 0., 14., body.h);
            self.s.control(track, id);
            let hot = app.thumb_drag.is_some()
                || self.s.feedback.hovered == Some(id)
                || self.s.feedback.focused == Some(id);
            let w = if hot { 7. } else { 4. };
            let y = (body.h - h) * app.offset.min(height - body.h) / (height - body.h);
            self.s.quad(
                track.at((track.w - w) / 2., y, w, h),
                w / 2.,
                if hot { p.gold } else { p.muted },
            );
        }
        self.notices(body);
        if let Some(until) = app.exit_until.filter(|t| *t > self.s.now()) {
            let width = (body.w - 24.).clamp(0., 278.);
            let toast = body.at((body.w - width) * 0.5, body.h - 60., width, 44.);
            self.s.quad(toast, 16., p.gold);
            self.s.quad(toast.inset(1., 1.), 15., p.card);
            Label::new(&self.say(t!("Press Back again to exit")), 14., p.gold)
                .align(Align::Center)
                .shrink_to_fit(10.)
                .paint(self.s, toast.inset(8., 0.));
            self.s
                .request_frame_in(until.saturating_duration_since(self.s.now()));
        }
        if matches!(app.page, Page::Terminal | Page::Console) {
            self.target_picker(pane, r);
        }
        if let Some(menu) = menu {
            self.menu_over(&menu, body, r);
        }
        (height, body.h)
    }
}
