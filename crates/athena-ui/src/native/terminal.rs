use super::{devices::device_icon, *};
use crate::desktop::LineTone;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn wrapped(line: &str, columns: usize, mut emit: impl FnMut(&str)) {
    let mut row = String::new();
    let mut width = 0;
    for c in line.chars() {
        if c == '\t' {
            let n = 8 - row.width() % 8;
            row.extend(std::iter::repeat_n(' ', n));
            width += n;
            continue;
        }
        if c.is_control() {
            continue;
        }
        let n = c.width().unwrap_or(0);
        if n > 0 && width + n > columns {
            emit(&row);
            row.clear();
            width = 0;
        }
        width += n;
        row.push(c);
    }
    emit(&row);
}
/// The devices whose terminal can be chosen, but for the one with this key, which is shown already. The nearest to use come
/// first.
pub(super) fn choices<'d>(
    devices: &'d [crate::desktop::PhoneItem],
    shown: Option<&str>,
) -> Vec<&'d crate::desktop::PhoneItem> {
    use crate::desktop::DevicePresence::{Online, Sleeping};
    let others = devices.iter().filter(|ph| Some(ph.key.as_str()) != shown);
    let mut choices: Vec<_> = others.filter(|ph| ph.paired).collect();
    choices.sort_by_key(|ph| match (&ph.link, &ph.presence) {
        (PhoneLink::Open { .. }, _) => 0,
        (PhoneLink::Opening(_), _) => 1,
        (_, Some(Online)) => 2,
        (_, Some(Sleeping)) => 3,
        _ => 4,
    });
    choices
}
impl App {
    pub fn targets_open(&self) -> bool {
        matches!(self.page, Page::Terminal | Page::Console)
            && self.expanded.as_deref() == Some("targets")
    }
}
impl Ui<'_> {
    fn code<'t>(&mut self, line: impl Into<Text<'t>>, ink: u32) {
        let app = self.app;
        let line = line.into();
        let line = &*line.said_in(app.words);
        let font = app
            .assets
            .mono(app.font)
            .unwrap_or_else(|| app.assets.icons.clone())
            .ligatures(app.ligatures);
        let size = 14.
            * if app.page == Page::Terminal {
                app.sizes.terminal(self.s.ui_scale)
            } else {
                self.s.text_scale
            };
        let columns = ((self.area.w - 28.) / font.width("M", size).max(1.)) as usize;
        wrapped(line, columns.max(1), |text| {
            let r = self.row(size * 1.55);
            if self.s.visible(r).h > 0. {
                self.s.quad(r, 0., self.p.card);
                font.paint(self.s, r.inset(12., 0.), size, ink, text);
            }
        });
    }
    pub fn console_header(&mut self) {
        if self.app.desk.is_none() {
            return;
        }
        let log = self.app.console_log;
        let mut r = self.row(42.);
        // Wide enough for title, device and tabs on one row; otherwise the device has a row of its own above the tabs.
        let wide = r.w >= 112. + 240. + 8. + 120.;
        if !wide {
            self.app.picker_slot.set(Some(r));
            r = self.row(42.);
        } else {
            self.app.assets.serif.paint(
                self.s,
                r.at(0., 8., 115., 32.),
                25.,
                self.p.ink,
                &self.say(t!("Console")),
            );
        }
        let room = r.w - 112.;
        let width = if wide {
            (room - 228.).clamp(240., 336.)
        } else {
            r.w
        };
        if wide {
            let picker = (room - width - 8.).min(220.);
            self.app
                .picker_slot
                .set(Some(r.at(r.w - width - 8. - picker, 0., picker, 42.)));
        }
        let titles =
            [t!("Events"), t!("Phone log"), t!("Copy"), t!("Clear")].map(|one| self.say(one));
        let parts = self.beside(r.at(r.w - width, 0., width, 44.), 0., &titles);
        let clear_action = if log {
            Action::ClearLog.confirm(t!("Clear the phone's log?"))
        } else {
            Action::ClearConsole.confirm(t!("Clear the events?"))
        };
        let actions = [
            (Action::ConsoleLog(false), !log),
            (Action::ConsoleLog(true), log),
            (Action::CopyConsole, false),
            (clear_action, false),
        ];
        for ((r, title), (action, active)) in parts.into_iter().zip(titles).zip(actions) {
            self.button(r, plain(title), action, active);
        }
    }
    pub(super) fn target_picker(&mut self, pane: Rect, window: Rect) {
        let app = self.app;
        let open = app.targets_open();
        // The console chooses its device as the terminal does, in the slot its header left for it.
        let console = app.page == Page::Console;
        let fetched;
        let devices: &[crate::desktop::PhoneItem] = if console {
            fetched = app.desk.as_ref().map(|d| d.phones()).unwrap_or_default();
            &fetched
        } else {
            &app.terminal_devices
        };
        let slot = app.picker_slot.get().filter(|_| console);
        if console && slot.is_none() {
            return;
        }
        // This device has a terminal of its own, and no log to follow here.
        let has_own = !console && app.desk.as_ref().is_some_and(|d| d.has_own_terminal());
        let own = has_own && app.terminal_choice == Some(TerminalChoice::Own);
        let own_name = self.say(self.own_name());
        let own_face = has_own.then(|| app.backend.profile_face()).flatten();
        let target = devices.iter().find(|ph| match &app.terminal_choice {
            Some(TerminalChoice::Device(key)) if !console => ph.key == *key,
            _ => ph.target && !own,
        });
        let name = match target {
            _ if own => own_name,
            Some(ph) => ph.name.clone(),
            None => self.say(t!("Choose device")),
        };
        let name = name.as_str();
        let right = pane.w - 130.;
        let width = match slot {
            Some(slot) => slot.w,
            None => (xen::Label::new(name, 14. * self.s.text_scale, self.p.ink)
                .measure_in(self.s)
                .width
                + 84.)
                .clamp(128., 242.)
                .min((right - if app.backend.is_computer() { 8. } else { 50. }).max(0.)),
        };
        let anchor = slot.unwrap_or_else(|| pane.at(right - width, 6., width, 42.));
        let id = self.ids.bind(Action::Expand("targets".into()));
        if open {
            // Eat outside clicks without touching the shell, its scroll position or editor.
            self.s.modal(|s| {
                s.on_key(Key::Back, id);
                s.hit(window, id);
            });
        }
        self.s.control(anchor, id);
        let hot = self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id);
        if !hot && !open {
            let fill = if self.p.bg < 0x808080 {
                &app.assets.target_dark
            } else {
                &app.assets.target_light
            };
            fill.paint(self.s, anchor.inset(0., 2.));
        }
        self.avatar(
            anchor.at(6., 6., 30., 30.),
            if own {
                own_face.as_ref()
            } else {
                target.and_then(|ph| ph.face.as_ref())
            },
            target.map_or("", device_icon),
        );
        let ink = match target {
            _ if own => self.p.ok,
            Some(ph) => self.state_of(ph).1,
            None => self.p.muted,
        };
        self.s.quad(anchor.at(28., 28., 10., 10.), 5., self.p.bg);
        self.s.quad(anchor.at(30., 30., 6., 6.), 3., ink);
        xen::Label::new(
            name,
            14.,
            if hot || open { self.p.gold } else { self.p.ink },
        )
        .shrink_to_fit(10.)
        .paint(self.s, anchor.at(44., 0., width - 70., 42.));
        self.icon(
            anchor.at(width - 27., 1., 24., 40.),
            if open { "" } else { "" },
            self.p.muted,
        );
        if !open {
            return;
        }
        let shown = target.map(|ph| ph.key.as_str());
        let mut choices = choices(devices, shown);
        if console {
            // Only a phone that is open has a log to follow.
            choices.retain(|ph| !ph.computer && matches!(ph.link, PhoneLink::Open { .. }));
        }
        let own_row = has_own && !own;
        let count = choices.len() + usize::from(own_row);
        let footer = if console || app.backend.is_computer() && (own || app.live.is_none()) {
            0.
        } else {
            40.
        };
        let width = (pane.w - 16.).min(288.);
        let height = (count.clamp(1, 7) as f32 * 46. + footer + 12.).min(pane.h - 62.);
        let x = (right - width).max(8.);
        let progress = app
            .expanded_at
            .map_or(1., |start| self.s.entrance(start, app.duration(160)));
        let popup = match slot {
            Some(slot) => Rect::new(
                (slot.x + slot.w - width).max(pane.x + 8.),
                slot.y + slot.h + 2. + 4. * progress,
                width,
                height,
            ),
            None => pane.at(x, 50. + 4. * progress, width, height),
        };
        self.panel(popup);
        let rows = popup.at(6., 6., width - 12., height - footer - 12.);
        if count == 0 {
            self.label(rows.inset(8., 0.), t!("No other device"), 13., self.p.muted);
        }
        self.target_rows(rows, own_row, &choices, &mut app.menu_list.borrow_mut());
        if footer > 0. && !app.backend.is_computer() {
            let (label, value) = if app.default_shell {
                (t!("Use Athena Shell"), "athena")
            } else {
                (t!("Use Default shell"), "default")
            };
            let action = Action::Preference("terminal.shell", value);
            let action = if app.live.is_some() {
                action.confirm(t!("End the current session and switch shells? The running program and unsent draft will be lost."))
            } else {
                action
            };
            self.button(
                popup.band(height - footer - 6., footer),
                label,
                action,
                false,
            );
        } else if footer > 0. {
            self.button(
                popup.band(height - footer - 6., footer),
                if app.commands {
                    t!("Return to live shell")
                } else {
                    t!("Command history & ADB")
                },
                Action::CommandMode(!app.commands),
                false,
            );
        }
    }
    /// A row for each of these devices, after one for the device Athena runs on if that can be chosen too.
    pub(super) fn target_rows(
        &mut self,
        rows: Rect,
        own: bool,
        choices: &[&crate::desktop::PhoneItem],
        list: &mut xen::ListState,
    ) {
        let app = self.app;
        let own_name = self.say(self.own_name());
        let own_face = own.then(|| app.backend.profile_face()).flatten();
        let ids = &mut *self.ids;
        let p = self.p;
        let count = choices.len() + usize::from(own);
        list.paint(self.s, rows, count, 46., 2, |s, index, row| {
            let ph = if own {
                index.checked_sub(1).map(|index| choices[index])
            } else {
                Some(choices[index])
            };
            let (name, face, action) = match ph {
                Some(ph) => (
                    ph.name.as_str(),
                    ph.face.as_ref(),
                    Action::Phone(ph.key.clone(), Phone::Target),
                ),
                None => (own_name.as_str(), own_face.as_ref(), Action::OwnTerminal),
            };
            let mut u = Ui {
                s,
                ids,
                app,
                p,
                area: row,
                y: 0.,
                inline: None,
                heard: None,
                font_anchor: None,
                menu: None,
            };
            u.surface(row.inset(0., 1.), action, p.card);
            let (state, ink) = match ph.map(|ph| u.state_of(ph)) {
                Some((state, ink)) => (u.say(state), ink),
                None => (String::new(), p.ok),
            };
            u.s.quad(row.at(8., 19., 8., 8.), 4., ink);
            u.avatar(
                row.at(24., 8., 30., 30.),
                face,
                ph.map_or("", |ph| device_icon(ph)),
            );
            let label = xen::Label::new(&state, 12., ink);
            let said = label.measure_in(u.s).width.min(row.w * 0.4);
            label.paint(u.s, row.at(row.w - said - 10., 0., said, row.h));
            xen::Label::new(name, 14., p.ink)
                .shrink_to_fit(10.)
                .paint(u.s, row.at(62., 0., row.w - 62. - said - 20., row.h));
        });
    }
    pub(super) fn own_name(&self) -> Sentence {
        if self.app.backend.is_computer() {
            t!("This computer")
        } else {
            t!("This phone")
        }
    }
    /// Why the chosen device has no terminal yet.
    fn chosen_state(&mut self) {
        let app = self.app;
        if let Some(TerminalChoice::Device(key)) = &app.terminal_choice
            && let Some(ph) = app.terminal_devices.iter().find(|ph| ph.key == *key)
            && !matches!(ph.link, PhoneLink::Open { .. })
        {
            let (state, ink) = self.state_of(ph);
            self.paragraph(plain(format!("{}: {}", ph.name, self.say(state))), ink);
        }
    }
    fn open_own_terminal(&mut self) {
        let desk = self.app.desk.as_ref();
        if desk.is_some_and(|desk| desk.has_own_terminal()) {
            let title = if self.app.backend.is_computer() {
                t!("Open a terminal on this computer")
            } else {
                t!("Open a terminal on this phone")
            };
            self.group([(title, Action::OwnTerminal, false)]);
        }
    }
    pub fn terminal(&mut self) {
        let Some(desk) = &self.app.desk else { return };
        if !self.app.backend.is_computer() {
            self.chosen_state();
            self.open_own_terminal();
            self.text(t!("Or choose a connected device above."));
            return;
        }
        let p = self.p;
        if let Some(note) = desk.note() {
            self.text(note);
        }
        self.chosen_state();
        let runs = desk.runs();
        if runs.is_empty() {
            self.y += 12.;
            self.open_own_terminal();
            self.text(t!("Commands and their output will appear here."));
            return;
        }
        let history = self.row(28.);
        self.button(
            history.at(history.w - 100., 0., 100., 28.),
            t!("Clear history"),
            Action::ClearRuns.confirm(t!("Clear the saved command history?")),
            false,
        );
        for run in runs.iter().rev() {
            let r = self.row(30.);
            let state = match run.code {
                _ if run.running => t!("Running"),
                Some(code) => t!("Exit {code}", code = code),
                None => t!("Stopped"),
            };
            let output = run.output.said_in(self.app.words);
            self.label(
                r.at(6., 0., (r.w - 144.).max(40.), r.h),
                plain(format!("{}  ·  {}", run.phone, self.say(state))),
                13.,
                p.muted,
            );
            let command = self.area.band(self.y, 22.);
            self.s
                .hit(command, self.ids.bind(Action::Suggest(run.line.clone())));
            self.code(plain(format!("› {}", run.line)), p.gold);
            let skip = output.lines().count().saturating_sub(400);
            if skip > 0 {
                let earlier = t!(
                    "… {count} earlier line · Copy includes all",
                    "… {count} earlier lines · Copy includes all",
                    count = skip
                );
                self.code(earlier, p.muted);
            }
            for line in output.lines().skip(skip) {
                self.code(plain(line), p.ink);
            }
            if run.cut {
                self.code(t!("Output truncated by the device"), p.danger);
            }
            self.button(
                r.at(r.w - 64., 0., 64., r.h),
                t!("Copy"),
                Action::Copy(output.clone().into_owned()),
                false,
            );
            if run.running {
                self.button(
                    r.at(r.w - 132., 0., 64., r.h),
                    t!("Stop"),
                    Action::Stop(run.id),
                    false,
                );
            }
        }
    }
    fn tone_color(&self, tone: LineTone) -> u32 {
        let p = self.p;
        match tone {
            LineTone::Good => p.ok,
            LineTone::Bad => p.danger,
            LineTone::Warn => p.gold,
            LineTone::Log => p.muted,
            LineTone::Info => p.ink,
        }
    }
    pub fn console(&mut self) {
        let Some(desk) = &self.app.desk else { return };
        if self.app.console_log {
            self.phone_log();
            return;
        }
        let lines = desk.console();
        if lines.is_empty() {
            self.text(t!("No events yet."));
            return;
        }
        for line in lines.iter().take(300).rev() {
            let c = self.tone_color(line.tone);
            let line = format!("{}  {}", self.say(&line.when), self.say(&line.text));
            self.code(plain(line), c);
        }
    }
    /// One phone's log, apart from Athena's events: which phone, how much matters, what to look for, and a pause.
    fn phone_log(&mut self) {
        let app = self.app;
        let Some(desk) = &app.desk else { return };
        let followed = desk.logcat();
        let target = desk.phones().into_iter().find(|phone| {
            phone.target && !phone.computer && matches!(phone.link, PhoneLink::Open { .. })
        });
        match (&followed, &target) {
            (None, None) => {
                self.text(t!("Choose a connected device above to follow its log."));
                return;
            }
            (None, Some(phone)) => {
                self.group([(
                    t!("Follow the log of {phone}", phone = &phone.name),
                    Action::FollowLog(Some(phone.key.clone())),
                    true,
                )]);
                return;
            }
            (Some(key), Some(phone)) if *key != phone.key => {
                self.group([
                    (
                        t!("Follow {phone} instead", phone = &phone.name),
                        Action::FollowLog(Some(phone.key.clone())),
                        true,
                    ),
                    (t!("Stop"), Action::FollowLog(None), false),
                ]);
            }
            _ => self.group([(t!("Stop following"), Action::FollowLog(None), false)]),
        }
        let level = app.log_level;
        self.group([
            (t!("All"), Action::LogLevel(0), level == 0),
            (t!("Info"), Action::LogLevel(1), level == 1),
            (t!("Warn"), Action::LogLevel(2), level == 2),
            (t!("Error"), Action::LogLevel(3), level == 3),
        ]);
        let r = self.row(48.).inset(0., 4.);
        let pause_w = 104.;
        let search = r.at(0., 0., r.w - pause_w - 6., r.h);
        let pause = r.at(r.w - pause_w, 0., pause_w, r.h);
        if let Some((Field::LogSearch, editor)) = self.inline.as_deref_mut() {
            self.s.quad(search, 10., self.p.gold);
            self.s.quad(search.inset(1., 1.), 9., self.p.card);
            editor.paint(
                self.s,
                search.inset(12., 2.),
                16.,
                self.p.ink,
                self.p.card,
                self.p.selected,
            );
        } else {
            let label = if app.log_query.is_empty() {
                t!("Search the log…").into()
            } else {
                plain(&app.log_query)
            };
            self.button(
                search,
                label,
                Action::Edit(Field::LogSearch, app.log_query.clone()),
                !app.log_query.is_empty(),
            );
        }
        let paused = app.log_paused.is_some();
        self.button(
            pause,
            if paused { t!("Resume") } else { t!("Pause") },
            Action::PauseLog(!paused),
            paused,
        );
        let lines = app.shown_log();
        if lines.is_empty() {
            self.text(if paused {
                t!("Nothing matches in the paused log.")
            } else {
                t!("No lines yet.")
            });
            return;
        }
        for line in lines.iter().take(500).rev() {
            let c = self.tone_color(line.tone);
            self.code(&line.text, c);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapping_preserves_combining_marks_and_filters_controls() {
        let mut rows = vec![];
        wrapped("界a\u{301}\u{0}b", 3, |row| rows.push(row.to_owned()));
        assert_eq!(rows, ["界a\u{301}", "b"]);
    }
}
