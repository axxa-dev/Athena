use super::*;
use crate::layout::Page as Area;
use std::cell::OnceCell;

/// A presentation snapshot lives until an owner notification, navigation or
/// user action. Authorization checks always remain in the backend.
#[derive(Default)]
pub(super) struct ViewData {
    pub system_motion: OnceCell<bool>,
    pub profile: OnceCell<(String, Option<Face>)>,
    pub network: OnceCell<Option<NetworkChoices>>,
    pub background: OnceCell<(Option<bool>, Option<bool>, Option<BatteryUse>)>,
    service: OnceCell<Option<ServiceInfo>>,
    managers: OnceCell<Vec<String>>,
    rivals: OnceCell<Vec<Rival>>,
    pub requests: OnceCell<Vec<AppRequest>>,
    apps: OnceCell<Vec<AppRow>>,
    icons: std::cell::RefCell<std::collections::HashMap<String, Option<xen::Picture>>>,
}
impl Ui<'_> {
    pub fn phone(&mut self) {
        let b = &self.app.backend;
        let main = self.app.page == Page::Connect;
        let layout = &self.app.layout;
        let area = if main { Area::Connect } else { Area::Device };
        let cards = layout.cards(area);
        let show_devices =
            main || (cards.contains(&CardId::Phones) && !layout.is_hidden(CardId::Phones));
        let (phones, guests) = if show_devices {
            (
                self.app
                    .desk
                    .as_ref()
                    .map(|d| d.phones())
                    .unwrap_or_default(),
                b.devices(),
            )
        } else {
            Default::default()
        };
        if main {
            self.hero(
                true,
                phones
                    .iter()
                    .filter(|ph| matches!(ph.link, PhoneLink::Open { .. }))
                    .count(),
                phones
                    .iter()
                    .filter(|ph| ph.paired)
                    .map(|p| p.key.as_str())
                    .chain(guests.iter().map(|g| g.id.0.as_str()))
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
            );
            self.requests();
            self.app_requests();
            if self.app.desk.is_some() {
                self.group([(
                    "+   Add device",
                    Action::Edit(Field::Add, String::new()),
                    false,
                )]);
            }
        } else {
            self.heading("T H I S   P H O N E", "Device");
        }
        let arranging = self.app.arranging;
        let lifted = self.app.lifted;
        // The lifted card keeps its slot (its height from the last frame) and is drawn last, over the others, where the
        // finger has carried it.
        let last: std::collections::HashMap<CardId, f32> = self
            .app
            .card_spans
            .borrow()
            .iter()
            .map(|(card, top, bottom)| (*card, bottom - top))
            .collect();
        let mut spans = Vec::new();
        let mut carried = None;
        for &card in cards {
            if layout.is_hidden(card) {
                continue;
            }
            let top = self.y;
            if lifted == Some(card)
                && let Some(height) = last.get(&card)
            {
                self.y += height;
                carried = Some((card, top));
            } else {
                self.arrangeable(card, area, main, &phones, &guests);
            }
            let span = self.area.band(top, self.y - top);
            if lifted.is_none() && self.s.visible(span).h > 0. {
                let id = self.ids.bind(Action::Lift(card));
                self.s.on_hold(span, id);
            }
            spans.push((card, top, self.y));
        }
        *self.app.card_spans.borrow_mut() = spans;
        if arranging {
            let hidden: Vec<CardId> = cards
                .iter()
                .copied()
                .filter(|card| layout.is_hidden(*card))
                .collect();
            if !hidden.is_empty() {
                self.section("Hidden");
                for card in hidden {
                    let r = self.row(48.).inset(0., 4.);
                    self.label(r.at(0., 0., r.w - 110., r.h), card.name(), 15., self.p.ink);
                    self.button(
                        r.at(r.w - 100., 0., 100., r.h),
                        "Show",
                        Action::Arrange(card, 0),
                        false,
                    );
                }
            }
        }
        if let Some((card, slot)) = carried {
            let end = self.y;
            let (origin, now) = self.app.drag_y;
            self.y = slot + (now - origin);
            let height = last.get(&card).copied().unwrap_or_default();
            let lift = self.area.band(self.y, height).inset(-8., -6.);
            self.s.quad(lift.inset(-6., -6.), 20., self.p.line);
            self.s.quad(lift, 14., self.p.raised);
            let start = self.y;
            self.arrangeable(card, area, main, &phones, &guests);
            // Its height as drawn now (its bar appears with arranging): the next frame's slot and lift fit it.
            let drawn = self.y - start;
            if let Some(span) = self
                .app
                .card_spans
                .borrow_mut()
                .iter_mut()
                .find(|span| span.0 == card)
            {
                span.2 = span.1 + drawn;
            }
            self.y = end;
        }
    }
    /// One card as the page shows it; while arranging, a bar above it says which card it is and moves or hides it.
    fn arrangeable(
        &mut self,
        card: CardId,
        area: Area,
        main: bool,
        phones: &[crate::desktop::PhoneItem],
        guests: &[DeviceRow],
    ) {
        if self.app.arranging {
            let r = self.row(44.).inset(0., 3.);
            self.label(r.at(0., 0., 22., r.h), "⠿", 18., self.p.muted);
            let pill = 96.;
            self.label(
                r.at(26., 0., (r.w - 26. - pill * 2. - 12.).max(0.), r.h),
                card.name(),
                14.,
                self.p.ink,
            );
            let other = format!("To {}", area.other().name());
            self.button(
                r.at(r.w - pill * 2. - 6., 0., pill, r.h),
                &other,
                Action::Arrange(card, 2),
                false,
            );
            self.button(
                r.at(r.w - pill, 0., pill, r.h),
                "Hide",
                Action::Arrange(card, 0),
                false,
            );
        }
        match card {
            CardId::Service => self.service(),
            CardId::Host => self.host(),
            CardId::Phones => {
                if self.app.desk.is_some() {
                    if !phones.is_empty() || guests.is_empty() {
                        self.phones(phones);
                    }
                    self.nearby();
                    if !main {
                        self.group([(
                            "+   Add device",
                            Action::Edit(Field::Add, String::new()),
                            false,
                        )]);
                    }
                }
                if !guests.is_empty() {
                    self.section(if phones.is_empty() {
                        "Paired devices"
                    } else {
                        "Computers"
                    });
                    self.guests(guests);
                }
            }
            CardId::Identity => self.identity(),
            CardId::Appearance => self.appearance(),
            CardId::Motion => self.motion(),
            CardId::Background => self.background(),
            CardId::Network => self.network(),
            CardId::About => self.about_summary(),
            CardId::Risks => self.risks(),
            CardId::Credits => self.credits(),
            CardId::Notices => self.licences(),
        }
    }
    fn service(&mut self) {
        let b = &self.app.backend;
        self.section("Privileged service");
        if let Some(service) = self.app.view.service.get_or_init(|| b.service()) {
            self.paragraph(&format!("Running as {}", service.runs_as), self.p.ok);
            self.text(&service.apis.join(" · "));
            for client in &service.clients {
                let row = self.row(46.);
                self.app_picture(row.at(0., 4., 38., 38.), &client.package, &client.package);
                self.label(
                    row.at(48., 0., row.w - 133., 46.),
                    &client.package,
                    13.,
                    self.p.ink,
                );
                self.label(
                    row.at(row.w - 82., 0., 82., 46.),
                    &client.api,
                    12.,
                    self.p.muted,
                );
            }
            self.group([
                (
                    "Restart",
                    Action::Start(StartMethod::Restart).confirm("Restart the active service?"),
                    false,
                ),
                (
                    "Stop",
                    Action::StopService.confirm("Stop the privileged service?"),
                    false,
                ),
            ]);
        } else if b.service_starting() {
            self.text("Starting…");
        } else {
            if b.adb_paired() {
                self.text("Wireless debugging · Paired. Start while Wireless debugging is on.");
                self.group([
                    ("Start", Action::Start(StartMethod::Wireless), true),
                    ("Pair again", Action::PairService, false),
                ]);
            } else {
                self.text("Wireless debugging · Pair using the code in the system notification, then start while connected to Wi-Fi.");
                // A phone that still trusts this app's key starts without pairing again, and marks it paired.
                self.group([
                    ("Pair this phone", Action::PairService, true),
                    ("Start", Action::Start(StartMethod::Wireless), false),
                ]);
            }
            if b.root_available() {
                self.group([(
                    "Start with root",
                    Action::Start(StartMethod::Root)
                        .confirm("Ask your root manager to start the service?"),
                    false,
                )]);
            }
            let command = b.service_command();
            if !command.is_empty() {
                self.group([("Copy start command", Action::Copy(command), false)]);
            }
        }
        if let Some(progress) = b.start_progress() {
            self.text(&progress);
        }
        let rivals = self.app.view.rivals.get_or_init(|| b.rivals());
        if !rivals.is_empty() {
            for rival in rivals {
                self.text(&rival.name);
            }
            self.group([(
                "Stop conflicting services",
                Action::StopRivals.confirm("Ask the system to stop the listed services?"),
                false,
            )]);
        }
        for manager in self
            .app
            .view
            .managers
            .get_or_init(|| b.installed_managers())
        {
            self.group([(manager, Action::OpenManager(manager.clone()), false)]);
        }
    }
    fn app_picture(&mut self, r: Rect, package: &str, label: &str) {
        if self.s.visible(r).h <= 0. {
            return;
        }
        let mut icons = self.app.view.icons.borrow_mut();
        if !icons.contains_key(package) {
            let pic = self.app.backend.app_icon(package).and_then(|bytes| {
                let pixels = image::load_from_memory(&bytes).ok()?.into_rgba8();
                if pixels.width() != pixels.height() {
                    return None;
                }
                Assets::circle(pixels.width(), pixels.into_raw())
            });
            if icons.len() >= 64 {
                icons.clear();
            }
            icons.insert(package.to_owned(), pic);
        }
        if let Some(Some(pic)) = icons.get(package) {
            pic.paint(self.s, r);
        } else {
            self.s.quad(r, r.w * 0.5, self.p.selected);
            let initial = label
                .chars()
                .find(|c| c.is_alphanumeric())
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            xen::Label::new(&initial, 17., self.p.gold)
                .align(xen::Align::Center)
                .paint(self.s, r);
        }
    }
    fn app_requests(&mut self) {
        for req in self
            .app
            .view
            .requests
            .get_or_init(|| self.app.backend.app_requests())
        {
            self.section("Waiting for approval");
            let row = self.row(52.);
            self.app_picture(row.at(0., 4., 44., 44.), &req.package, &req.label);
            xen::Label::new(&req.label, 16., self.p.ink)
                .shrink_to_fit(11.)
                .paint(self.s, row.at(54., 0., row.w - 54., 52.));
            self.text(&req.package);
            self.text(&req.place);
            self.text(&req.signed_by);
            self.text(&req.apis.join(" · "));
            self.group([
                ("Deny", Action::Dismiss(req.id.clone()), false),
                (
                    "One hour",
                    Action::Grant(req.id.clone(), Allow::OneHour),
                    false,
                ),
                (
                    "Always",
                    Action::Grant(req.id.clone(), Allow::Always)
                        .confirm(format!("Allow {} without an expiry?", req.label)),
                    false,
                ),
            ]);
        }
    }
    pub fn access(&mut self) {
        self.heading("P E R M I S S I O N S", "Access");
        self.notice_history();
        self.requests();
        self.app_requests();
        let app = self.app;
        let b = &app.backend;
        self.group([
            (
                "Computers",
                Action::Access(AccessTab::Computers),
                app.access == AccessTab::Computers,
            ),
            (
                "Apps",
                Action::Access(AccessTab::Apps),
                app.access == AccessTab::Apps,
            ),
        ]);
        self.group(AccessSort::ALL.map(|s| (s.name(), Action::Sort(s), app.sort == s)));
        if let Some((Field::Search, editor)) = self.inline.as_deref_mut() {
            let r = self.area.band(self.y, 48.).inset(0., 4.);
            self.y += 48.;
            self.s.quad(r, 10., self.p.gold);
            self.s.quad(r.inset(1., 1.), 9., self.p.card);
            editor.paint(
                self.s,
                r.inset(12., 2.),
                16.,
                self.p.ink,
                self.p.card,
                self.p.selected,
            );
        } else {
            self.group([(
                if app.query.is_empty() {
                    "Search…"
                } else {
                    &app.query
                },
                Action::Edit(Field::Search, app.query.clone()),
                false,
            )]);
        }
        if app.access == AccessTab::Computers {
            let mut rows = b.devices();
            rows.retain(|d| {
                matches_search(&app.query, &[&d.who, &d.id.0], d.always, d.seconds_left)
            });
            app.sort.apply(
                &mut rows,
                |d| d.who.to_lowercase(),
                |d| d.seconds_left,
                |d| d.since,
            );
            if rows.is_empty() {
                self.text("No matching computers.");
            }
            for d in rows {
                let r = self.row(68.);
                self.avatar(r.at(0., 10., 46., 46.), d.face.as_ref(), "");
                self.label(r.at(56., 6., r.w - 150., 26.), &d.who, 15., self.p.ink);
                self.label(r.at(56., 32., r.w - 150., 26.), &d.left, 13., self.p.muted);
                self.button(
                    r.at(r.w - 90., 10., 90., 44.),
                    "Revoke",
                    Action::Revoke(d.id).confirm(format!("Revoke access for {}?", d.who)),
                    false,
                );
            }
        } else {
            let mut rows: Vec<_> = app.view.apps.get_or_init(|| b.apps()).iter().collect();
            rows.retain(|d| {
                matches_search(
                    &app.query,
                    &[&d.label, &d.package, &d.place, &d.apis.join(" ")],
                    d.always,
                    d.seconds_left,
                )
            });
            app.sort.apply(
                &mut rows,
                |d| d.label.to_lowercase(),
                |d| d.seconds_left,
                |d| d.since,
            );
            if rows.is_empty() {
                self.text("No matching apps.");
            }
            for d in rows {
                let r = self.row(60.);
                self.app_picture(r.at(0., 8., 44., 44.), &d.package, &d.label);
                xen::Label::new(&d.label, 15., self.p.ink)
                    .shrink_to_fit(10.)
                    .paint(self.s, r.at(54., 2., r.w - 152., 27.));
                self.label(r.at(54., 29., r.w - 152., 25.), &d.left, 13., self.p.muted);
                self.button(
                    r.at(r.w - 90., 7., 90., 44.),
                    "Revoke",
                    Action::RevokeApp(d.id.clone())
                        .confirm(format!("Revoke access for {}?", d.label)),
                    false,
                );
                self.text(&d.package);
                self.text(&format!("{} · {}", d.place, d.apis.join(" · ")));
            }
        }
    }
    pub fn activity(&mut self) {
        let b = &self.app.backend;
        let diagnostics = self.app.page == Page::Diagnostics;
        self.heading(
            "T H I S   P H O N E",
            if diagnostics {
                "Diagnostics"
            } else {
                "Activity"
            },
        );
        let activity = ("Activity", Action::Nav(Page::Activity), !diagnostics);
        let problems = ("Diagnostics", Action::Nav(Page::Diagnostics), diagnostics);
        if self.app.desk.as_ref().is_some_and(|d| {
            d.phones()
                .iter()
                .any(|phone| matches!(phone.link, PhoneLink::Open { .. }))
        }) {
            self.group([
                activity,
                problems,
                ("Terminal", Action::Nav(Page::Terminal), false),
            ]);
        } else {
            self.group([activity, problems]);
        }
        let rows = if diagnostics {
            self.pair("Host", if b.host_on() { "On" } else { "Off" });
            self.pair(
                "Wireless pairing",
                if b.adb_paired() {
                    "Paired"
                } else {
                    "Not paired"
                },
            );
            self.pair(
                "Root",
                if b.root_available() {
                    "Available"
                } else {
                    "Unavailable"
                },
            );
            if let Some(s) = b.service() {
                self.pair("Service", &s.runs_as);
            }
            b.problems()
        } else {
            b.activity()
        };
        if rows.is_empty() {
            self.text(if diagnostics {
                "No problems reported."
            } else {
                "No activity yet."
            });
            return;
        }
        if !diagnostics {
            let r = self.row(46.);
            self.button(
                r.at(r.w - 138., 3., 138., 38.),
                "Clear app history",
                Action::ClearActivity.confirm(
                    "Clear app history? Pending requests and network activity will remain.",
                ),
                false,
            );
        }
        for row in rows {
            let color = match row.tone {
                Tone::Bad => self.p.danger,
                Tone::Good => self.p.ok,
                Tone::Warn => self.p.gold,
            };
            self.y += 8.;
            self.paragraph(&row.what, color);
            let mut meta = format!("{} · {}", row.who, row.when);
            if row.count > 1 {
                meta.push_str(&format!(" · ×{}", row.count));
            }
            self.text(&meta);
            if !row.detail.is_empty() {
                self.text(&row.detail);
            }
            self.y += 8.;
            let line = self.row(1.);
            self.s.quad(line, 0., self.p.line);
        }
    }
}
