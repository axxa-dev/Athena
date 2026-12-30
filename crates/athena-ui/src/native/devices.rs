use super::{extensions::Extend, *};
use crate::{
    desktop::{DevicePresence, PhoneItem},
    extensions::OpenedFor,
};
use athena_plugin_api::Kind;
/// The icon of a device with no picture of its own.
pub fn device_icon(ph: &PhoneItem) -> &'static str {
    if ph.computer { "" } else { "" }
}
impl Ui<'_> {
    pub fn hero(&mut self, phone: bool, phones: &[PhoneItem], guests: &[DeviceRow]) {
        let connected = (phones.iter())
            .filter(|ph| matches!(ph.link, PhoneLink::Open { .. }))
            .count();
        let paired = (phones.iter().filter(|ph| ph.paired))
            .map(|ph| ph.key.as_str())
            .chain(guests.iter().map(|g| g.id.0.as_str()))
            .collect::<std::collections::HashSet<_>>()
            .len();
        let small = self.area.w < 480.;
        let p = self.p;
        let h = if small { 195. } else { 228. };
        let start = self.y;
        self.y += 12.;
        self.heading(
            if phone {
                t!("This phone")
            } else {
                t!("Overview")
            },
            if phone { t!("Connect") } else { t!("Devices") },
        );
        let line = self.row(26.);
        self.s.quad(line.at(0., 10., 6., 6.), 3., p.ok);
        self.label(
            line.at(12., 0., 200., 26.),
            plain(format!(
                "{} · {}",
                self.say(t!(
                    "{count} connected",
                    "{count} connected",
                    count = connected
                )),
                self.say(t!("{count} paired", "{count} paired", count = paired))
            )),
            13.,
            p.ink,
        );
        self.y += 14.;
        let button = self.row(44.).at(0., 0., 142., 44.);
        if phone {
            if let Some(code) = self.app.backend.connect_code() {
                self.button(button, t!("Copy code"), Action::Copy(code), true);
            } else {
                self.button(button, t!("Turn host on"), Action::Host(true), true);
            }
        } else {
            self.button(
                button,
                t!("+   Add device"),
                Action::Edit(Field::Add, String::new()),
                true,
            );
        }
        self.y = start + h;
    }
    pub fn devices(&mut self) {
        let d = self.app.desk.as_ref().unwrap();
        let (phones, guests) = (d.phones(), d.guests());
        self.hero(false, &phones, &guests);
        if let Some(note) = d.note() {
            self.text(note);
        }
        self.requests();
        self.known(&phones, &guests);
        self.y += 12.;
        self.text(t!("End-to-end encrypted"));
    }
    pub fn nearby(&mut self) {
        let Some(desk) = &self.app.desk else { return };
        let nearby = desk.nearby();
        if !nearby.is_empty() {
            self.section(t!("Nearby"));
            for item in nearby {
                let r = self.row(64.);
                self.label(
                    r.at(0., 0., r.w - 103., 32.),
                    plain(&item.name),
                    15.,
                    self.p.ink,
                );
                self.label(
                    r.at(0., 29., r.w - 103., 27.),
                    plain(&item.address),
                    12.,
                    self.p.muted,
                );
                self.button(
                    r.at(r.w - 100., 8., 100., 44.),
                    t!("Add"),
                    Action::Phone(item.key, Phone::Nearby),
                    false,
                );
            }
        }
    }
    /// The devices this one can reach, those near it, and those that can reach it.
    pub fn known(&mut self, phones: &[PhoneItem], guests: &[DeviceRow]) {
        if phones.is_empty() && guests.is_empty() {
            self.nearby();
            return self.first();
        }
        self.phones(phones);
        self.nearby();
        if !guests.is_empty() {
            self.section(t!("Can reach this device"));
            self.guests(guests);
        }
    }
    /// For whoever has no device here yet: how one is added.
    fn first(&mut self) {
        self.section(t!("Your first device"));
        let steps = [
            t!(
                "Open Athena on the other device too: the app on a phone, this program on a computer."
            ),
            t!(
                "On the same network it appears here by itself. From elsewhere, add it by the connect code you copy there."
            ),
            t!(
                "Tap the five numbers in the same order on both. From then on they know each other."
            ),
        ];
        let all = self.area;
        for (n, step) in (1..).zip(steps) {
            let number = all.at(0., self.y, 26., 21. * self.s.text_scale);
            self.label(number, plain(n.to_string()), 14., self.p.gold);
            self.area = all.at(26., 0., all.w - 26., all.h);
            self.text(step);
            self.area = all;
            self.y += 6.;
        }
        let site = Action::Url("https://athena.axxa.dev/".to_owned());
        self.group([(t!("Get Athena  ↗"), site, false)]);
    }
    fn phones(&mut self, phones: &[PhoneItem]) {
        for paired in [true, false] {
            let mut rows = phones.iter().filter(|ph| ph.paired == paired).peekable();
            if rows.peek().is_none() {
                continue;
            }
            self.section(if paired {
                t!("Paired devices")
            } else {
                t!("New devices")
            });
            for ph in rows {
                self.phone_row(ph);
            }
        }
    }
    /// What a device is now, in a word, and its colour.
    pub fn state_of(&self, ph: &PhoneItem) -> (Sentence, u32) {
        let p = self.p;
        match (&ph.pairing, &ph.link, &ph.presence) {
            (Some(_), ..) => (t!("Pairing"), p.gold),
            (_, PhoneLink::Open { .. }, _) if ph.paired => (t!("Connected"), p.ok),
            (_, PhoneLink::Open { .. }, _) => (t!("Unpaired"), p.muted),
            (_, PhoneLink::Opening(_), _) => (t!("Connecting…"), p.gold),
            (_, PhoneLink::Failed(_), _) => (t!("Failed"), p.danger),
            (.., Some(DevicePresence::Sleeping)) => (t!("Sleeping"), p.gold),
            (.., Some(DevicePresence::Online)) => (t!("Online"), p.ok),
            _ => (t!("Offline"), p.muted),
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
            (Some(_), _) => (t!("Cancel"), Action::Answer(Peer::Out(k.clone()), None)),
            (_, PhoneLink::Open { .. }) if ph.paired => (t!("Terminal"), op(Phone::Terminal)),
            (_, PhoneLink::Open { .. }) => (t!("Pair"), op(Phone::Pair)),
            (_, PhoneLink::Opening(_)) => (t!("Cancel"), op(Phone::Disconnect)),
            (_, PhoneLink::Failed(_)) => (t!("Retry"), op(Phone::Connect)),
            _ => (t!("Connect"), op(Phone::Connect)),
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
                    t!("Current target").into()
                } else {
                    self.begin(&ph.seen)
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
        self.button(more, plain("•••"), Action::Expand(k.clone()), expanded);
        if expanded {
            self.open_menu(more, 288.);
            // The key whole, on two lines.
            let (start, end) = k.split_at(k.len() / 2);
            self.menu_note(plain(start));
            self.menu_note(plain(end));
            match &ph.link {
                PhoneLink::Open { serial } => {
                    if !serial.is_empty() {
                        self.menu_note(plain(serial));
                        self.option(t!("Copy serial"), Action::Copy(serial.clone()), false);
                    }
                    if ph.paired {
                        self.option(t!("Set as target"), op(Phone::Target), ph.target);
                        let kind = if ph.computer {
                            Kind::Computer
                        } else {
                            Kind::Phone
                        };
                        for (title, id, page) in self.pages_for(kind) {
                            let on = OpenedFor::Device(k.clone());
                            let open = Action::Extend(Extend::Open(id, page, on));
                            self.option(plain(title), open, false);
                        }
                    }
                    self.option(t!("Disconnect"), op(Phone::Disconnect), false);
                }
                PhoneLink::Opening(detail) => self.menu_note(self.begin(detail)),
                _ => {}
            }
            self.danger(
                t!("Forget device"),
                op(Phone::Forget).confirm(t!(
                    "Forget {name} and remove the saved connection?",
                    name = &ph.name
                )),
            );
        }
        if let PhoneLink::Failed(reason) = &ph.link {
            self.paragraph(self.begin(reason), p.danger);
        }
        if let Some(pairing) = &ph.pairing {
            match pairing {
                PhonePairing::Choose(numbers) => self.pad(Peer::Out(k.clone()), numbers),
                PhonePairing::Asking => self.text(t!("Waiting for the other device…")),
                PhonePairing::Answered => {
                    self.text(t!("Tap the same sequence on the other device."))
                }
            }
        }
    }
    pub fn requests(&mut self) {
        for req in self.app.backend.device_requests() {
            self.section(t!("Pairing request"));
            let r = self.row(56.);
            self.avatar(r.at(0., 4., 44., 44.), req.face.as_ref(), "");
            self.label(
                r.at(55., 0., r.w - 55., 56.),
                (req.name.as_deref()).map_or_else(|| t!("New device").into(), plain),
                16.,
                self.p.ink,
            );
            self.text(plain(&req.key));
            self.pad(Peer::Incoming(req.id), &req.numbers);
        }
    }
    fn pad(&mut self, peer: Peer, numbers: &[u8]) {
        self.text(t!("Tap the numbers in the same order on both devices."));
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
                plain(n.to_string()),
                Action::Tap(peer.clone(), numbers.to_vec(), n),
                used.contains(&n),
            );
        }
        let words = used
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join("  ");
        self.text(t!("Your sequence: {words}", words = words));
        self.group([
            (t!("Clear"), Action::ClearSequence, false),
            (t!("Cancel pairing"), Action::Answer(peer, None), false),
        ]);
    }
    pub fn guests(&mut self, guests: &[DeviceRow]) {
        for g in guests {
            let r = self.row(70.);
            self.avatar(r.at(0., 10., 44., 44.), g.face.as_ref(), "");
            self.label(
                r.at(54., 5., r.w - 153., 30.),
                plain(&g.who),
                15.,
                self.p.ink,
            );
            self.label(r.at(54., 34., r.w - 153., 23.), &g.left, 12., self.p.muted);
            self.button(
                r.at(r.w - 92., 12., 92., 44.),
                t!("Unpair"),
                Action::Revoke(g.id.clone()).confirm(t!("Revoke access for {who}?", who = &g.who)),
                false,
            );
            for service in &g.services {
                let r = self.row(52.);
                self.label(
                    r.at(54., 1., r.w - 153., 26.),
                    t!("Reaches {service}", service = &service.name),
                    14.,
                    self.p.ink,
                );
                self.label(
                    r.at(54., 26., r.w - 153., 22.),
                    &service.left,
                    12.,
                    self.p.muted,
                );
                self.button(
                    r.at(r.w - 92., 4., 92., 44.),
                    t!("Revoke"),
                    Action::RevokeService(g.id.clone(), service.name.clone()).confirm(t!(
                        "Stop {who} from reaching {service}?",
                        who = &g.who,
                        service = &service.name
                    )),
                    false,
                );
            }
        }
    }
}
