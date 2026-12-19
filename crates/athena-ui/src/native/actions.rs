use super::*;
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
    fn execute(&mut self, action: Action) -> Result<(), String> {
        let b = self.backend.clone();
        let desk = || self.desk.as_deref().ok_or("No device connection");
        match action {
            Action::RefreshDiagnostics => self.read_diagnostics(),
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
                self.live = None;
                self.terminal_target = None;
            }
            Action::Host(on) => b.set_host(on)?,
            Action::Copy(text) => {
                b.copy(&text)?;
                self.notices.post("Copied", Kind::Success);
            }
            Action::Edit(field, value) => {
                let kind = match field {
                    Field::Search => InputKind::Search,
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
            Action::Expand(key) => {
                self.expanded = (self.expanded.as_ref() != Some(&key)).then_some(key);
                self.expanded_at = Some(std::time::Instant::now());
                if self.targets_open() {
                    if !self.backend.is_computer()
                        && let Some(live) = &mut self.live
                    {
                        live.hide_keyboard();
                    }
                    self.target_list.get_mut().scroll(Scroll::Home);
                }
            }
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
                        self.follow = self.page == Page::Terminal;
                    }
                    Phone::Terminal => {
                        d.set_target(&key);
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
                    let live = self.live.as_mut().ok_or("No active session")?;
                    if !live.active(TermKey::Compose) {
                        return Err("A command is still running".into());
                    }
                    if !live.active(TermKey::Keyboard) {
                        live.press(TermKey::Keyboard)?;
                    }
                    live.editor(false).ok_or("Session closed")?.set(line);
                } else {
                    self.open_field(Field::Command, Editor::new(InputKind::Text, line));
                }
                self.history = None;
            }
            Action::Stop(id) => desk()?.stop_run(id),
            Action::ClearRuns => desk()?.clear_runs(),
            Action::CopyConsole => {
                let text = desk()?
                    .console()
                    .iter()
                    .map(|line| format!("{}  {}", line.when, line.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                return self.execute(Action::Copy(text));
            }
            Action::ClearConsole => desk()?.clear_console(),
            Action::Logcat(on) => desk()?.set_logcat(on)?,
            Action::Renderer(choice) => {
                b.set_preference("renderer", settings::renderer_id(choice))?;
                self.renderer = choice;
                self.renderer_change = Some(choice);
                self.expanded = None;
            }
            Action::Appearance(v) => b.set_appearance(v)?,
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
                    .ok_or("Cannot load the selected family")?;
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
                    b.fonts().ok_or("Font picker unavailable")?.pick(tx)?;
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
                        .post("Network updated. Restart to apply.", Kind::Success);
                }
                self.expanded = None;
            }
            Action::Url(url) => b.open_url(url)?,
            Action::Access(tab) => {
                b.set_preference(AccessTab::PREFERENCE, tab.id())?;
                self.access = tab;
                self.offset = 0.;
            }
            Action::Sort(sort) => self.sort = sort,
            Action::Revoke(id) => b.revoke_device(&id)?,
            Action::RevokeApp(id) => b.revoke_app(&id)?,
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
                self.notices.post(format!("Stopped {count}"), Kind::Success);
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
            Action::ResetLayout => self.keep_layout(initial_layout())?,
            Action::DoneArranging => {
                self.arranging = false;
                self.lifted = None;
            }
        }
        Ok(())
    }
    /// Show `layout` and keep it in the preferences.
    pub(super) fn keep_layout(&mut self, layout: Layout) -> Result<(), String> {
        self.backend
            .set_preference(Layout::PREFERENCE, &layout.to_line())?;
        self.layout = layout;
        Ok(())
    }
    /// The lifted `card` passes a neighbour once the finger at `y` is past that neighbour's middle, as drawn last frame: a
    /// tall and a short card swapped this way do not swap back under a resting finger.
    pub(super) fn carry(&mut self, card: CardId, y: f32) {
        let spans = self.card_spans.borrow().clone();
        let Some(at) = spans.iter().position(|(c, ..)| *c == card) else {
            return;
        };
        let middle = |(_, top, bottom): (CardId, f32, f32)| (top + bottom) * 0.5;
        let past = if at + 1 < spans.len() && y > middle(spans[at + 1]) {
            spans[at + 1].0
        } else if at > 0 && y < middle(spans[at - 1]) {
            spans[at - 1].0
        } else {
            return;
        };
        let page = self.layout.page_of(card);
        if let Some(index) = self.layout.cards(page).iter().position(|c| *c == past) {
            self.layout.place(card, index);
        }
    }
    fn submit(&mut self) -> Result<(), String> {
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
                self.desk
                    .as_ref()
                    .ok_or("No terminal")?
                    .run(editor.text())?;
                editor.set("");
                self.history = None;
                self.draft.clear();
                self.follow = true;
                return Ok(());
            }
            Field::Search => self.query = value.to_owned(),
            Field::Name => b.set_profile_name(value)?,
            Field::Add => {
                self.desk
                    .as_ref()
                    .ok_or("No device backend")?
                    .add_phone(value)?;
                self.offset = 0.;
                self.notices
                    .post("Tap the same sequence on both devices", Kind::Success);
            }
            Field::Rename(key) => self
                .desk
                .as_ref()
                .ok_or("No device backend")?
                .rename(key, value)?,
            Field::Relay => {
                let mut net = b.network().ok_or("Network settings unavailable")?;
                net.reach = NetworkChoices::RELAY.into();
                net.relay = value.to_owned();
                b.set_network(&net)?;
            }
            Field::Accent => {
                let hex = value.trim_start_matches('#');
                if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return Err("Use a six-digit RGB colour".into());
                }
                let [_, r, g, b1] = u32::from_str_radix(hex, 16).unwrap().to_be_bytes();
                b.set_accent(Accent::Custom(theme::Hsla::from_rgb((r, g, b1))))?;
            }
        }
        self.field = None;
        Ok(())
    }
    pub(super) fn handle_edit(&mut self, edit: Input) {
        match edit {
            Input::Submit => self.apply(Action::Submit),
            Input::Cancel => self.field = None,
            Input::Type => {
                if let Some((Field::Search, editor)) = &self.field {
                    self.query = editor.text().to_owned();
                    if self.backend.is_computer() {
                        self.offset = 0.;
                    }
                }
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
            Input::Blur if matches!(self.field, Some((Field::Name | Field::Rename(_), _))) => {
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
            Err(_) => Err("Font picker closed".into()),
            Ok(value) => value,
        };
        self.picking = None;
        let result = result.and_then(|bytes| {
            let Some(bytes) = bytes else { return Ok(()) };
            let face = xen::Typeface::new(bytes.as_slice())?;
            self.backend
                .fonts()
                .ok_or("No font storage")?
                .save(&bytes)?;
            self.assets.custom = Some(face);
            self.execute(Action::Font("custom"))
        });
        if let Err(e) = result {
            self.notices.post(e, Kind::Error);
        }
    }
}
