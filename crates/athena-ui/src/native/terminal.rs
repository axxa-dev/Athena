use super::*;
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
impl App {
    pub fn targets_open(&self) -> bool {
        matches!(self.page, Page::Terminal | Page::Console)
            && self.expanded.as_deref() == Some("targets")
    }
}
impl Ui<'_> {
    fn code(&mut self, line: &str, ink: u32) {
        let app = self.app;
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
                "Console",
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
        let [events, phone, copy, clear] = r.at(r.w - width, 0., width, 44.).columns(2.);
        self.button(events, "Events", Action::ConsoleLog(false), !log);
        self.button(phone, "Phone log", Action::ConsoleLog(true), log);
        self.button(copy, "Copy", Action::CopyConsole, false);
        let clear_action = if log {
            Action::ClearLog.confirm("Clear the phone's log?")
        } else {
            Action::ClearConsole.confirm("Clear the events?")
        };
        self.button(clear, "Clear", clear_action, false);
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
        let target = devices.iter().find(|ph| ph.target);
        let name = target.map_or("Choose device", |ph| ph.name.as_str());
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
            target.and_then(|ph| ph.face.as_ref()),
            "",
        );
        let connected = target.is_some_and(|ph| matches!(ph.link, PhoneLink::Open { .. }));
        self.s.quad(anchor.at(28., 28., 10., 10.), 5., self.p.bg);
        self.s.quad(
            anchor.at(30., 30., 6., 6.),
            3.,
            if connected { self.p.ok } else { self.p.muted },
        );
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
        let choices = devices
            .iter()
            .filter(|ph| {
                ph.paired && matches!(ph.link, PhoneLink::Open { .. }) && !(console && ph.computer)
            })
            .collect::<Vec<_>>();
        let footer = if !console && (app.live.is_some() || !app.backend.is_computer()) {
            40.
        } else {
            0.
        };
        let width = (pane.w - 16.).min(288.);
        let height = (choices.len().clamp(1, 5) as f32 * 46. + footer + 12.).min(pane.h - 62.);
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
        if choices.is_empty() {
            self.label(
                rows.inset(8., 0.),
                "No connected devices",
                13.,
                self.p.muted,
            );
        }
        let ids = &mut *self.ids;
        let p = self.p;
        app.menu_list
            .borrow_mut()
            .paint(self.s, rows, choices.len(), 46., 2, |s, index, row| {
                let ph = choices[index];
                let mut u = Ui {
                    s,
                    ids,
                    app,
                    p,
                    area: row,
                    y: 0.,
                    inline: None,
                    font_anchor: None,
                    menu: None,
                };
                u.surface(
                    row.inset(0., 1.),
                    Action::Phone(ph.key.clone(), Phone::Target),
                    if ph.target { p.selected } else { p.card },
                );
                u.avatar(row.at(7., 7., 32., 32.), ph.face.as_ref(), "");
                xen::Label::new(&ph.name, 14., if ph.target { p.gold } else { p.ink })
                    .shrink_to_fit(10.)
                    .paint(u.s, row.at(49., 0., row.w - 86., row.h));
                if ph.target {
                    u.icon(row.at(row.w - 33., 3., 28., 40.), "", p.gold);
                }
            });
        if footer > 0. && !app.backend.is_computer() {
            let (label, value) = if app.default_shell {
                ("Use Athena Shell", "athena")
            } else {
                ("Use Default shell", "default")
            };
            let action = Action::Preference("terminal.shell", value);
            let action = if app.live.is_some() {
                action.confirm("End the current session and switch shells? The running program and unsent draft will be lost.")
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
                    "Return to live shell"
                } else {
                    "Command history & ADB"
                },
                Action::CommandMode(!app.commands),
                false,
            );
        }
    }
    pub fn terminal(&mut self) {
        let Some(desk) = &self.app.desk else { return };
        if !self.app.backend.is_computer() {
            self.text("Choose a connected device to open a terminal.");
            return;
        }
        let p = self.p;
        if let Some(note) = desk.note() {
            self.text(note);
        }
        let runs = desk.runs();
        if runs.is_empty() {
            self.y += 12.;
            self.text("Commands and their output will appear here.");
            return;
        }
        let history = self.row(28.);
        self.button(
            history.at(history.w - 100., 0., 100., 28.),
            "Clear history",
            Action::ClearRuns.confirm("Clear the saved command history?"),
            false,
        );
        for run in runs.iter().rev() {
            let r = self.row(30.);
            let state = if run.running {
                "Running".into()
            } else {
                run.code.map_or("Stopped".into(), |c| format!("Exit {c}"))
            };
            self.label(
                r.at(6., 0., (r.w - 144.).max(40.), r.h),
                &format!("{}  ·  {state}", run.phone),
                13.,
                p.muted,
            );
            let command = self.area.band(self.y, 22.);
            self.s
                .hit(command, self.ids.bind(Action::Suggest(run.line.clone())));
            self.code(&format!("› {}", run.line), p.gold);
            let lines = run.output.lines().count();
            let skip = lines.saturating_sub(400);
            if skip > 0 {
                self.code(
                    &format!("… {skip} earlier lines · Copy includes all"),
                    p.muted,
                );
            }
            for line in run.output.lines().skip(skip) {
                self.code(line, p.ink);
            }
            if run.cut {
                self.code("Output truncated by the device", p.danger);
            }
            self.button(
                r.at(r.w - 64., 0., 64., r.h),
                "Copy",
                Action::Copy(run.output.clone()),
                false,
            );
            if run.running {
                self.button(
                    r.at(r.w - 132., 0., 64., r.h),
                    "Stop",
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
            self.text("No events yet.");
            return;
        }
        for line in lines.iter().take(300).rev() {
            let c = self.tone_color(line.tone);
            self.code(&format!("{}  {}", line.when, line.text), c);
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
                self.text("Choose a connected device above to follow its log.");
                return;
            }
            (None, Some(phone)) => {
                let label = format!("Follow the log of {}", phone.name);
                self.group([(
                    label.as_str(),
                    Action::FollowLog(Some(phone.key.clone())),
                    true,
                )]);
                return;
            }
            (Some(key), Some(phone)) if *key != phone.key => {
                let label = format!("Follow {} instead", phone.name);
                self.group([
                    (
                        label.as_str(),
                        Action::FollowLog(Some(phone.key.clone())),
                        true,
                    ),
                    ("Stop", Action::FollowLog(None), false),
                ]);
            }
            _ => self.group([("Stop following", Action::FollowLog(None), false)]),
        }
        let level = app.log_level;
        self.group([
            ("All", Action::LogLevel(0), level == 0),
            ("Info", Action::LogLevel(1), level == 1),
            ("Warn", Action::LogLevel(2), level == 2),
            ("Error", Action::LogLevel(3), level == 3),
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
                "Search the log…"
            } else {
                app.log_query.as_str()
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
            if paused { "Resume" } else { "Pause" },
            Action::PauseLog(!paused),
            paused,
        );
        let lines = app.shown_log();
        if lines.is_empty() {
            self.text(if paused {
                "Nothing matches in the paused log."
            } else {
                "No lines yet."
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
