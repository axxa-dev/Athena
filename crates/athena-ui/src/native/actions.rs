use super::*;
use crate::desktop::{ConsoleItem, LineTone};
impl App {
    pub(super) fn apply(&mut self, action: Action) {
        if action != Action::Back {
            self.exit_until = None;
        }
        self.view = Default::default();
        if let Err(e) = self.execute(action) {
            self.notices.post(e, Kind::Error);
        }
    }
    fn execute(&mut self, action: Action) -> Result<(), Sentence> {
        let b = self.backend.clone();
        let desk = || self.desk.as_deref().ok_or(t!("No device connection"));
        match action {
            Action::RefreshDiagnostics => self.read_diagnostics(),
            Action::Extend(step) => self.extend(step)?,
            Action::CopyDiagnostics => {
                return self.execute(Action::Copy(self.diagnostic_summary.clone()));
            }
            Action::Scrollbar { .. } => {
                self.scroll(0, Scroll::Pages(1.));
            }
            Action::ResetSize(axis) => self.reset_size(axis),
            Action::Scale(track) => self.reset_size(track.axis),
            Action::Separate(on) => self.separate(on),
            Action::Window(command) => self.window_command = Some(command),
            Action::Nav(p) => self.go(p),
            Action::Fold if self.narrow => {
                self.overlay = !self.overlay;
                self.field = None;
            }
            Action::Fold => self.fold = Some(!self.compact),
            Action::Back => self.back(),
            Action::ClearNotice(id) => self.notices.dismiss(id),
            Action::ClearNotices => {
                self.notices.clear();
                self.expanded = None;
            }
            Action::ViewNotice(id, destination, request) => {
                self.notices.dismiss(id);
                self.go(destination);
                if !request {
                    self.expanded = Some("notices".into());
                }
            }
            Action::Confirm(q, a) => {
                self.field = None;
                self.confirm = Some((q, *a));
            }
            Action::Cancel => self.confirm = None,
            Action::Accept => {
                if let Some((_, a)) = self.confirm.take() {
                    return self.execute(a);
                }
            }
            Action::PlainInput => {
                if let Some(live) = &mut self.live {
                    live.plain_input()?;
                }
            }
            Action::Attach | Action::Dictate => {
                if let Some(live) = &mut self.live {
                    live.pick(b.as_ref(), action == Action::Dictate)?;
                }
            }
            Action::Terminal(key) => {
                if self.page == Page::Terminal
                    && !self.commands
                    && let Some(live) = &mut self.live
                {
                    live.press(key)?;
                }
            }
            Action::CommandMode(commands) => {
                if !b.is_computer() {
                    return Ok(());
                }
                self.commands = commands;
                self.expanded = None;
                self.follow = true;
                self.field = None;
                if commands {
                    self.open_field(Field::Command, Editor::new(InputKind::Text, ""));
                }
            }
            Action::Reconnect => {
                if let Some(TerminalChoice::Device(key)) = &self.terminal_choice {
                    desk()?.connect(key);
                }
                self.live = None;
                self.terminal_target = None;
            }
            Action::Host(on) => b.set_host(on)?,
            Action::Copy(text) => {
                b.copy(&text)?;
                self.notices.post(t!("Copied"), Kind::Success);
            }
            Action::Edit(field, value) => {
                let kind = match field {
                    Field::Search | Field::Settings | Field::LogSearch | Field::Extension(_) => {
                        InputKind::Search
                    }
                    Field::Relay | Field::Add => InputKind::Address,
                    _ => InputKind::Text,
                };
                let mut editor = Editor::new(kind, value);
                if matches!(field, Field::Name | Field::Rename(_)) {
                    editor.select(0, editor.text().len());
                }
                self.open_field(field, editor);
                self.history = None;
            }
            Action::Submit => self.submit()?,
            Action::CloseField => self.field = None,
            #[cfg(not(target_os = "android"))]
            Action::Rekey(id) => self.rekeying = (self.rekeying != Some(id)).then_some(id),
            #[cfg(not(target_os = "android"))]
            Action::OwnKeys(id) => self.own_keys(id),
            Action::StopSeeking => {
                self.sought.clear();
                self.field = None;
                self.offset = 0.;
            }
            Action::Expand(key) => {
                self.expanded = (self.expanded.as_ref() != Some(&key)).then_some(key);
                self.expanded_at = Some(std::time::Instant::now());
                if self.targets_open()
                    && !self.backend.is_computer()
                    && let Some(live) = &mut self.live
                {
                    live.hide_keyboard();
                }
                self.menu_list.get_mut().scroll(Scroll::Home);
            }
            Action::OwnTerminal => {
                self.terminal_choice = Some(TerminalChoice::Own);
                self.expanded = None;
                if self.page != Page::Terminal {
                    self.go(Page::Terminal);
                }
            }
            Action::Lending(on) => desk()?.set_lending(on)?,
            Action::Applications => desk()?.show_lending()?,
            // Its window is one of another run.
            #[cfg(target_os = "linux")]
            Action::Lent(_) => {}
            Action::Phone(key, op) => {
                let d = desk()?;
                match op {
                    Phone::Connect => d.connect(&key),
                    Phone::Disconnect => d.disconnect(&key),
                    Phone::Pair => d.pair(&key),
                    Phone::Forget => {
                        d.forget(&key)?;
                        self.expanded = None;
                    }
                    Phone::Target => {
                        d.set_target(&key);
                        self.expanded = None;
                        if self.page == Page::Terminal {
                            // One that is not open is opened: `connect` leaves an open one alone.
                            d.connect(&key);
                        }
                        if self.page != Page::Console {
                            self.terminal_choice = Some(TerminalChoice::Device(key.clone()));
                        }
                        self.follow = self.page == Page::Terminal;
                        // The console's device is the terminal's: choosing it there shows its log.
                        if self.page == Page::Console
                            && !d.phones().iter().any(|ph| ph.key == key && ph.computer)
                        {
                            self.log_paused = None;
                            self.console_log = true;
                            d.set_logcat(Some(key))?;
                        }
                    }
                    Phone::Terminal => {
                        d.set_target(&key);
                        self.terminal_choice = Some(TerminalChoice::Device(key));
                        self.go(Page::Terminal);
                    }
                    Phone::Picture => d.choose_phone_picture(&key),
                    Phone::ClearPicture => d.clear_phone_picture(&key)?,
                    Phone::Nearby => d.add_nearby(&key)?,
                }
            }
            Action::Tap(peer, numbers, n) => {
                if !numbers.contains(&n) {
                    return Ok(());
                }
                if self
                    .sequence
                    .as_ref()
                    .is_none_or(|(p, ns, _)| p != &peer || *ns != numbers)
                {
                    self.sequence = Some((peer.clone(), numbers.clone(), vec![]));
                }
                let tapped = &mut self.sequence.as_mut().unwrap().2;
                if !tapped.contains(&n) {
                    tapped.push(n);
                }
                if tapped.len() == numbers.len() {
                    let sequence = tapped.clone();
                    return self.execute(Action::Answer(peer, Some(sequence)));
                }
            }
            Action::Answer(peer, sequence) => {
                self.sequence = None;
                match peer {
                    Peer::Out(key) => desk()?.answer_pairing(&key, sequence),
                    Peer::Incoming(id) => b.answer_pairing(&id, sequence)?,
                }
            }
            Action::ClearSequence => self.sequence = None,
            Action::History(older) => {
                if !b.is_computer() {
                    if let Some(live) = &mut self.live
                        && live.active(TermKey::Compose)
                    {
                        live.plain_input()?;
                        live.show_recent = true;
                    }
                    return Ok(());
                }
                let runs = desk()?.runs();
                if runs.is_empty() {
                    return Ok(());
                }
                if self.field.is_none() && older {
                    self.open_field(Field::Command, Editor::new(InputKind::Text, ""));
                    self.history = None;
                }
                if let Some((Field::Command, editor)) = &mut self.field {
                    if self.history.is_none() {
                        self.draft = editor.text().into();
                    }
                    self.history = if older {
                        Some(self.history.map_or(0, |i| i + 1).min(runs.len() - 1))
                    } else {
                        self.history.and_then(|i| i.checked_sub(1))
                    };
                    editor.set(
                        self.history
                            .and_then(|i| runs.get(i))
                            .map_or(&self.draft, |run| &run.line),
                    );
                }
            }
            Action::Suggest(line) => {
                if !b.is_computer() {
                    let live = self.live.as_mut().ok_or(t!("No active session"))?;
                    if !live.active(TermKey::Compose) {
                        return Err(t!("A command is still running"));
                    }
                    if !live.active(TermKey::Keyboard) {
                        live.press(TermKey::Keyboard)?;
                    }
                    live.editor(false).ok_or(t!("Session closed"))?.set(line);
                } else {
                    self.open_field(Field::Command, Editor::new(InputKind::Text, line));
                }
                self.history = None;
            }
            Action::Stop(id) => desk()?.stop_run(id),
            Action::ClearRuns => desk()?.clear_runs(),
            Action::CopyConsole => {
                let lines = if self.console_log {
                    self.shown_log()
                } else {
                    desk()?.console()
                };
                let text = lines
                    .iter()
                    .rev()
                    .map(|line| {
                        let text = line.text.said_in(self.words);
                        if self.console_log {
                            text.into_owned()
                        } else {
                            format!("{}  {text}", line.when.said_in(self.words))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                return self.execute(Action::Copy(text));
            }
            Action::ClearConsole => desk()?.clear_console(),
            Action::ConsoleLog(on) => {
                self.console_log = on;
                self.expanded = None;
                self.offset = 0.;
            }
            Action::FollowLog(key) => {
                self.expanded = None;
                self.log_paused = None;
                desk()?.set_logcat(key)?;
            }
            Action::LogLevel(level) => self.log_level = level,
            Action::PauseLog(on) => {
                self.log_paused = if on { Some(desk()?.log()) } else { None };
            }
            Action::ClearLog => {
                self.log_paused = None;
                desk()?.clear_log();
            }
            Action::Renderer(choice) => {
                b.set_preference("renderer", settings::renderer_id(choice))?;
                self.renderer = choice;
                self.renderer_change = Some(choice);
                self.expanded = None;
            }
            Action::Appearance(v) => b.set_appearance(v)?,
            Action::Failure(step) => {
                b.failure(step)?;
                self.view.failures = Default::default();
            }
            Action::CopyFailure(name) => {
                return self.execute(Action::Copy(b.failure_text(&name)?));
            }
            Action::Language(step) => {
                b.language(step)?;
                self.expanded = None;
            }
            Action::Accent(v) => b.set_accent(v)?,
            Action::Motion(v) => {
                b.set_preference(Motion::PREFERENCE, v.id())?;
                self.motion = v;
                self.expanded = None;
            }
            Action::Preference(k, v) => {
                b.set_preference(k, v)?;
                match k {
                    "background" => self.background = v == "on",
                    "announce" => self.announced = v == "on",
                    "terminal.ligatures" => self.ligatures = v == "on",
                    "terminal.shell" => {
                        self.default_shell = v == "default";
                        self.expanded = None;
                        self.live = None;
                        self.terminal_target = None;
                    }
                    "switch_side" => self.left = v == "left",
                    _ => (),
                }
            }
            Action::InstalledFont(name) => {
                self.assets
                    .catalog
                    .get(&name)
                    .ok_or(t!("Cannot load the selected family"))?;
                b.set_preference("terminal.font", &format!("family:{name}"))?;
                self.assets.installed = Some(name);
                self.font = "installed";
                self.expanded = None;
            }
            Action::Font(id) => {
                b.set_preference("terminal.font", id)?;
                self.font = id;
                self.expanded = None;
            }
            Action::PickFont => {
                if self.picking.is_none() {
                    let (tx, rx) = tokio::sync::oneshot::channel();
                    b.fonts().ok_or(t!("Font picker unavailable"))?.pick(tx)?;
                    self.picking = Some(rx);
                }
            }
            Action::Picture => b.choose_profile_picture()?,
            Action::ClearPicture => b.clear_profile_picture()?,
            Action::Reset => b.reset_identity()?,
            Action::Startup(on) => {
                desk()?.set_startup(on)?;
                self.startup = Ok(desk()?.startup()?);
            }
            Action::Network(network) => {
                if b.set_network(&network)? {
                    self.notices
                        .post(t!("Network updated. Restart to apply."), Kind::Success);
                }
                self.expanded = None;
            }
            Action::Url(url) => b.open_url(&url)?,
            Action::Update(step) => {
                b.update(step)?;
                if step == UpdateStep::Restart {
                    self.window_command = Some(xen::WindowCommand::Close);
                }
            }
            Action::Access(tab) => {
                b.set_preference(AccessTab::PREFERENCE, tab.id())?;
                self.access = tab;
                self.offset = 0.;
            }
            Action::Sort(sort) => self.sort = sort,
            Action::Revoke(id) => b.revoke_device(&id)?,
            Action::RevokeService(id, service) => b.revoke_service(&id, &service)?,
            Action::RevokeApp(id) => b.revoke_app(&id)?,
            Action::RevokeAppLink(link) => b.revoke_app_link(&link)?,
            Action::Grant(id, how) => b.allow_app(&id, how)?,
            Action::Dismiss(id) => b.dismiss_app(&id),
            Action::ClearActivity => b.clear_activity(),
            Action::Start(method) => b.start_service(method)?,
            Action::StopService => b.stop_service()?,
            Action::PairService => b.begin_pairing()?,
            Action::Overlay => b.open_overlay_settings()?,
            Action::Battery => b.open_battery_settings()?,
            Action::BatteryManager => b.open_battery_manager()?,
            Action::Restore => b.configure_wireless_restore()?,
            Action::OpenManager(package) => b.open_manager(&package)?,
            Action::StopRivals => {
                let count = b.stop_rivals()?;
                self.notices.post(
                    t!(
                        "{count} service stopped",
                        "{count} services stopped",
                        count = count
                    ),
                    Kind::Success,
                );
            }
            Action::Flag(flag, on) => b.set_flag(flag, on)?,
            Action::Lift(_) => {}
            Action::Arrange(card, dir) => {
                let mut layout = self.layout.clone();
                match dir {
                    0 => layout.set_hidden(card, !layout.is_hidden(card)),
                    _ => layout.move_to(card, layout.page_of(card).other()),
                }
                self.keep_layout(layout)?;
            }
            Action::ResetLayout => {
                self.keep_layout(initial_layout())?;
                self.notices
                    .post(t!("The cards are back where they were."), Kind::Success);
            }
            Action::DoneArranging => {
                self.arranging = false;
                self.lifted = None;
            }
        }
        Ok(())
    }
    /// Show `layout` and keep it in the preferences.
    pub(super) fn keep_layout(&mut self, layout: Layout) -> Result<(), Sentence> {
        self.backend
            .set_preference(Layout::PREFERENCE, &layout.to_line())?;
        self.layout = layout;
        Ok(())
    }
    /// The log lines the console shows, newest first: the paused copy or the live log, at the chosen priority and up, and
    /// holding the searched words (any case).
    pub(super) fn shown_log(&self) -> Vec<ConsoleItem> {
        let lines = match &self.log_paused {
            Some(lines) => lines.clone(),
            None => self.desk.as_ref().map(|d| d.log()).unwrap_or_default(),
        };
        let query = fold(&self.log_query);
        lines
            .into_iter()
            .filter(|line| log_rank(line.tone) >= self.log_level)
            .filter(|line| {
                let text = || fold(&line.text.said_in(self.words));
                query.is_empty() || text().contains(&query)
            })
            .collect()
    }
    /// The lifted `card` follows the finger to `y`, and takes a neighbour's place once it has gone over half of that
    /// neighbour (heights as drawn last frame); the finger's origin moves by the neighbour so the card stays under it.
    pub(super) fn carry(&mut self, card: CardId, y: f32) {
        self.drag_y.1 = y;
        let spans = self.card_spans.borrow().clone();
        let Some(index) = spans.iter().position(|(c, ..)| *c == card) else {
            return;
        };
        let heights: Vec<f32> = spans.iter().map(|(_, top, bottom)| bottom - top).collect();
        let Some((to, shift)) = step(index, self.drag_y.1 - self.drag_y.0, &heights) else {
            return;
        };
        let page = self.layout.page_of(card);
        if let Some(place) = self
            .layout
            .cards(page)
            .iter()
            .position(|c| *c == spans[to].0)
        {
            self.layout.place(card, place);
            self.drag_y.0 += shift;
            // Until the next frame draws the new order, the spans are laid out as it will draw them: a second move before
            // that frame must not pass the same neighbour again.
            let mut top = spans[0].1;
            let mut order = spans;
            let moved = order.remove(index);
            order.insert(to, moved);
            for span in &mut order {
                let height = span.2 - span.1;
                *span = (span.0, top, top + height);
                top += height;
            }
            *self.card_spans.borrow_mut() = order;
        }
    }
    fn submit(&mut self) -> Result<(), Sentence> {
        let Some((field, editor)) = &mut self.field else {
            return Ok(());
        };
        let value = editor.text().trim();
        let b = &self.backend;
        match field {
            Field::Command => {
                if value.is_empty() {
                    return Ok(());
                }
                let Some(TerminalChoice::Device(key)) = &self.terminal_choice else {
                    return Err(t!("Choose the device to run it on"));
                };
                (self.desk.as_ref().ok_or(t!("No terminal"))?).run(key, editor.text())?;
                editor.set("");
                self.history = None;
                self.draft.clear();
                self.follow = true;
                return Ok(());
            }
            // Each letter was told already.
            Field::Extension(_) => {}
            Field::Search => self.query = value.to_owned(),
            Field::Settings => self.sought = value.to_owned(),
            Field::LogSearch => self.log_query = value.to_owned(),
            Field::Name => b.set_profile_name(value)?,
            Field::Add => {
                self.desk
                    .as_ref()
                    .ok_or(t!("No device backend"))?
                    .add_phone(value)?;
                self.offset = 0.;
                self.notices.post(t!("Device added"), Kind::Success);
            }
            Field::Rename(key) => self
                .desk
                .as_ref()
                .ok_or(t!("No device backend"))?
                .rename(key, value)?,
            Field::Relay => {
                let mut net = b.network().ok_or(t!("Network settings unavailable"))?;
                net.reach = NetworkChoices::RELAY.into();
                net.relay = value.to_owned();
                b.set_network(&net)?;
            }
            Field::Accent => {
                let [_, r, g, blue] = colour(value)?.to_be_bytes();
                b.set_accent(Accent::Custom((r, g, blue)))?;
            }
            Field::Page(shade) => {
                let (shade, colour) = (*shade, colour(value)?);
                let own = self.own_page();
                let (background, text) = match shade {
                    Shade::Background => (colour, own.text),
                    Shade::Text => (own.background, colour),
                };
                // The others follow from the two again.
                self.take_own(theme::Own {
                    background,
                    text,
                    apart: Default::default(),
                })?;
            }
            Field::Theme => {
                let (own, accent) = theme::read(value).ok_or(t!(
                    "This is no theme. It names three colours at least: bg, fg and accent."
                ))?;
                b.set_accent(accent)?;
                self.take_own(own)?;
                self.notices
                    .post(t!("This is your own theme now"), Kind::Success);
            }
        }
        self.field = None;
        Ok(())
    }
    /// The page the person made, or what is seen now if they made none.
    pub(super) fn own_page(&self) -> theme::Own {
        let b = &self.backend;
        let now = || b.appearance().own(b.system_dark().unwrap_or(true));
        self.own.unwrap_or_else(now)
    }
    fn take_own(&mut self, own: theme::Own) -> Result<(), Sentence> {
        let own_page = Appearance::Own(own);
        self.backend.set_preference(OWN_PAGE, &own_page.id())?;
        self.own = Some(own);
        self.backend.set_appearance(own_page)
    }
    pub(super) fn handle_edit(&mut self, edit: Input) {
        match edit {
            Input::Submit => self.apply(Action::Submit),
            Input::Cancel if matches!(self.field, Some((Field::Settings, _))) => {
                self.apply(Action::StopSeeking);
            }
            Input::Cancel => self.field = None,
            Input::Type => {
                if let Some((field, editor)) = &self.field {
                    let words = match field {
                        Field::LogSearch => Some(&mut self.log_query),
                        Field::Settings => Some(&mut self.sought),
                        Field::Search => Some(&mut self.query),
                        _ => None,
                    };
                    // It may be told of a letter when the field only moved.
                    if let Some(words) = words.filter(|words| *words != editor.text()) {
                        editor.text().clone_into(words);
                        let stays = *field == Field::LogSearch
                            || *field == Field::Search && !self.backend.is_computer();
                        if !stays {
                            self.offset = 0.;
                        }
                    }
                }
                self.write_extension();
                self.history = None;
            }
            Input::Previous | Input::Next => self.apply(Action::History(edit == Input::Previous)),
            Input::Complete => {
                if let Some((Field::Command, editor)) = &self.field
                    && let Some(s) = self.suggestions(editor.text()).into_iter().next()
                {
                    self.apply(Action::Suggest(s));
                }
            }
            Input::Blur
                if matches!(
                    self.field,
                    Some((
                        Field::Name | Field::Rename(_) | Field::Settings | Field::Extension(_),
                        _
                    ))
                ) =>
            {
                self.field = None
            }
            Input::Blur | Input::Dismiss => (),
        }
    }
    pub(super) fn suggestions(&self, line: &str) -> Vec<String> {
        if line.trim().is_empty() {
            return vec![];
        }
        let Some(desk) = &self.desk else {
            return vec![];
        };
        let recent = desk
            .runs()
            .into_iter()
            .map(|run| run.line)
            .collect::<Vec<_>>();
        completion::suggest(line, &recent)
    }
    pub(super) fn poll_font(&mut self) {
        use tokio::sync::oneshot::error::TryRecvError;
        let Some(rx) = &mut self.picking else { return };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(_) => Err(t!("Font picker closed")),
            Ok(value) => value,
        };
        self.picking = None;
        let result = result.and_then(|bytes| {
            let Some(bytes) = bytes else { return Ok(()) };
            let face = xen::Typeface::new(bytes.as_slice()).map_err(Sentence::quoted)?;
            self.backend
                .fonts()
                .ok_or(t!("No font storage"))?
                .save(&bytes)?;
            self.assets.custom = Some(face);
            self.execute(Action::Font("custom"))
        });
        if let Err(e) = result {
            self.notices.post(e, Kind::Error);
        }
    }
}

/// How much a log line matters, for the priority filter: errors 3, warnings 2, information 1, the rest 0.
pub(super) fn log_rank(tone: LineTone) -> u8 {
    match tone {
        LineTone::Bad => 3,
        LineTone::Warn => 2,
        LineTone::Info => 1,
        LineTone::Good | LineTone::Log => 0,
    }
}

/// Where a card dragged `moved` pixels from its place goes among cards of `heights`, starting at `index`: past a neighbour
/// once it has gone over half of it. The new index, and how far the finger's origin moves with it.
pub(super) fn step(index: usize, moved: f32, heights: &[f32]) -> Option<(usize, f32)> {
    if moved > 0. {
        let next = *heights.get(index + 1)?;
        (moved > next / 2.).then_some((index + 1, next))
    } else {
        let before = *heights.get(index.checked_sub(1)?)?;
        (-moved > before / 2.).then_some((index - 1, -before))
    }
}

/// `#rrggbb`, also without its sign.
fn colour(text: &str) -> Result<u32, Sentence> {
    let text = format!("#{}", text.trim().trim_start_matches('#'));
    themes::read_colour(&text).ok_or(t!("Use a six-digit RGB colour"))
}
