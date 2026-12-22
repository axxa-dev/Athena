use super::*;
use crate::desktop::{DevicePresence, PhoneItem};
/// The icon of a device with no picture of its own.
pub fn device_icon(ph: &PhoneItem) -> &'static str {
    if ph.computer { "" } else { "" }
}
impl Ui<'_> {
    pub fn hero(&mut self, phone: bool, connected: usize, paired: usize) {
        let small = self.area.w < 480.;
        let p = self.p;
        let h = if small { 195. } else { 228. };
        let start = self.y;
        self.y += 12.;
        self.heading(
            if phone {
                "T H I S   P H O N E"
            } else {
                "O V E R V I E W"
            },
            if phone { "Connect" } else { "Devices" },
        );
        let line = self.row(26.);
        self.s.quad(line.at(0., 10., 6., 6.), 3., p.ok);
        self.label(
            line.at(12., 0., 200., 26.),
            &format!("{connected} connected · {paired} paired"),
            13.,
            p.ink,
        );
        self.y += 14.;
        let button = self.row(44.).at(0., 0., 142., 44.);
        if phone {
            if let Some(code) = self.app.backend.connect_code() {
                self.button(button, "Copy code", Action::Copy(code), true);
            } else {
                self.button(button, "Turn host on", Action::Host(true), true);
            }
        } else {
            self.button(
                button,
                "+   Add device",
                Action::Edit(Field::Add, String::new()),
                true,
            );
        }
        self.y = start + h;
    }
    pub fn devices(&mut self) {
        let d = self.app.desk.as_ref().unwrap();
        let phones = d.phones();
        self.hero(
            false,
            phones
                .iter()
                .filter(|p| matches!(p.link, PhoneLink::Open { .. }))
                .count(),
            phones.iter().filter(|p| p.paired).count(),
        );
        if let Some(note) = d.note() {
            self.text(note);
        }
        self.requests();
        self.phones(&phones);
        self.nearby();
        self.y += 12.;
        self.text("End-to-end encrypted");
    }
    pub fn nearby(&mut self) {
        let Some(desk) = &self.app.desk else { return };
        let nearby = desk.nearby();
        if !nearby.is_empty() {
            self.section("Nearby");
            for item in nearby {
                let r = self.row(64.);
                self.label(r.at(0., 0., r.w - 103., 32.), &item.name, 15., self.p.ink);
                self.label(
                    r.at(0., 29., r.w - 103., 27.),
                    &item.address,
                    12.,
                    self.p.muted,
                );
                self.button(
                    r.at(r.w - 100., 8., 100., 44.),
                    "Add",
                    Action::Phone(item.key, Phone::Nearby),
                    false,
                );
            }
        }
    }
    pub fn phones(&mut self, phones: &[PhoneItem]) {
        let mut any = false;
        for paired in [true, false] {
            let mut rows = phones.iter().filter(|ph| ph.paired == paired).peekable();
            if rows.peek().is_none() {
                continue;
            }
            self.section(if paired {
                "Paired devices"
            } else {
                "New devices"
            });
            for ph in rows {
                any = true;
                self.phone_row(ph);
            }
        }
        if !any {
            self.section("Paired devices");
            self.text(
                "No devices yet. Use a connect code from the other device or select one nearby.",
            );
        }
    }
    /// What a device is now, in a word, and its colour.
    pub fn state_of(&self, ph: &PhoneItem) -> (&'static str, u32) {
        let p = self.p;
        match (&ph.pairing, &ph.link, &ph.presence) {
            (Some(_), ..) => ("Pairing", p.gold),
            (_, PhoneLink::Open { .. }, _) if ph.paired => ("Connected", p.ok),
            (_, PhoneLink::Open { .. }, _) => ("Unpaired", p.muted),
            (_, PhoneLink::Opening(_), _) => ("Connecting…", p.gold),
            (_, PhoneLink::Failed(_), _) => ("Failed", p.danger),
            (.., Some(DevicePresence::Sleeping)) => ("Sleeping", p.gold),
            (.., Some(DevicePresence::Online)) => ("Online", p.ok),
            _ => ("Offline", p.muted),
        }
    }
    fn phone_row(&mut self, ph: &PhoneItem) {
        let p = self.p;
        let compact = self.area.w < 530.;
        let k = &ph.key;
        let op = |op| Action::Phone(k.clone(), op);
        let r = self.row(84.).inset(0., 2.);
        let (state, ink) = self.state_of(ph);
        let (title, action) = match (&ph.pairing, &ph.link) {
            (Some(_), _) => ("Cancel", Action::Answer(Peer::Out(k.clone()), None)),
            (_, PhoneLink::Open { .. }) if ph.paired => ("Terminal", op(Phone::Terminal)),
            (_, PhoneLink::Open { .. }) => ("Pair", op(Phone::Pair)),
            (_, PhoneLink::Opening(_)) => ("Cancel", op(Phone::Disconnect)),
            (_, PhoneLink::Failed(_)) => ("Retry", op(Phone::Connect)),
            _ => ("Connect", op(Phone::Connect)),
        };
        self.panel(r);
        let picture = r.at(11., 19., 42., 42.);
        if self.app.backend.is_computer() {
            self.editable_picture(
                picture,
                ph.face.as_ref(),
                device_icon(ph),
                op(Phone::Picture),
                op(Phone::ClearPicture),
            );
        } else {
            self.avatar(picture, ph.face.as_ref(), device_icon(ph));
        }
        let w = if compact { 78. } else { 112. };
        let text_w = r.w - w - 121.;
        let title_r = r.at(64., 11., if compact { text_w } else { text_w - 112. }, 30.);
        self.editable_name(title_r, &ph.name, Field::Rename(k.clone()), 15.);
        if compact {
            self.label(r.at(64., 41., text_w, 23.), state, 12., ink);
        } else {
            self.label(
                r.at(64., 41., text_w - 112., 23.),
                if ph.target {
                    "Current target"
                } else {
                    &ph.seen
                },
                12.,
                p.muted,
            );
            self.s.quad(r.at(r.w - w - 174., 37., 6., 6.), 3., ink);
            self.label(r.at(r.w - w - 161., 18., 105., 44.), state, 13., ink);
        }
        self.button(r.at(r.w - w - 52., 18., w, 44.), title, action, false);
        let more = r.at(r.w - 46., 18., 39., 44.);
        let expanded = self.app.expanded.as_ref() == Some(k);
        self.button(more, "•••", Action::Expand(k.clone()), expanded);
        if expanded {
            self.open_menu(more, 288.);
            // The key whole, on two lines.
            let (start, end) = k.split_at(k.len() / 2);
            self.menu_note(start);
            self.menu_note(end);
            match &ph.link {
                PhoneLink::Open { serial } => {
                    if !serial.is_empty() {
                        self.menu_note(serial);
                        self.option("Copy serial", Action::Copy(serial.clone()), false);
                    }
                    if ph.paired {
                        self.option("Set as target", op(Phone::Target), ph.target);
                    }
                    self.option("Disconnect", op(Phone::Disconnect), false);
                }
                PhoneLink::Opening(detail) => self.menu_note(detail),
                _ => {}
            }
            self.danger(
                "Forget device",
                op(Phone::Forget).confirm(format!(
                    "Forget {} and remove the saved connection?",
                    ph.name
                )),
            );
        }
        if let PhoneLink::Failed(reason) = &ph.link {
            self.paragraph(reason, p.danger);
        }
        if let Some(pairing) = &ph.pairing {
            match pairing {
                PhonePairing::Choose(numbers) => self.pad(Peer::Out(k.clone()), numbers),
                PhonePairing::Asking => self.text("Waiting for the other device…"),
                PhonePairing::Answered => self.text("Tap the same sequence on the other device."),
            }
        }
    }
    pub fn requests(&mut self) {
        for req in self.app.backend.device_requests() {
            self.section("Pairing request");
            let r = self.row(56.);
            self.avatar(r.at(0., 4., 44., 44.), req.face.as_ref(), "");
            self.label(
                r.at(55., 0., r.w - 55., 56.),
                req.name.as_deref().unwrap_or("New device"),
                16.,
                self.p.ink,
            );
            self.text(&req.key);
            self.pad(Peer::Incoming(req.id), &req.numbers);
        }
    }
    fn pad(&mut self, peer: Peer, numbers: &[u8]) {
        self.text("Tap the numbers in the same order on both devices.");
        let used = self
            .app
            .sequence
            .as_ref()
            .filter(|(p, ns, _)| p == &peer && ns == numbers)
            .map_or(&[][..], |(_, _, seq)| seq.as_slice());
        let r = self.row(58.);
        let w = (r.w / numbers.len().max(1) as f32).min(68.);
        for (i, &n) in numbers.iter().enumerate() {
            self.button(
                r.at(w * i as f32, 3., w - 5., 50.),
                &n.to_string(),
                Action::Tap(peer.clone(), numbers.to_vec(), n),
                used.contains(&n),
            );
        }
        let words = used
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join("  ");
        self.text(&format!("Your sequence: {words}"));
        self.group([
            ("Clear", Action::ClearSequence, false),
            ("Cancel pairing", Action::Answer(peer, None), false),
        ]);
    }
    pub fn guests(&mut self, guests: &[DeviceRow]) {
        for g in guests {
            let r = self.row(70.);
            self.avatar(r.at(0., 10., 44., 44.), g.face.as_ref(), "");
            self.label(r.at(54., 5., r.w - 153., 30.), &g.who, 15., self.p.ink);
            self.label(r.at(54., 34., r.w - 153., 23.), &g.left, 12., self.p.muted);
            self.button(
                r.at(r.w - 92., 12., 92., 44.),
                "Unpair",
                Action::Revoke(g.id.clone()).confirm(format!("Revoke access for {}?", g.who)),
                false,
            );
        }
    }
}
