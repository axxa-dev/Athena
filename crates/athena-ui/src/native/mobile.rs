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
    pub languages: OnceCell<Option<LanguageChoices>>,
    pub failures: OnceCell<Option<Failures>>,
    pub updates: OnceCell<Option<Updates>>,
    pub background: OnceCell<(Option<bool>, Option<bool>, Option<BatteryUse>)>,
    service: OnceCell<Option<ServiceInfo>>,
    managers: OnceCell<Vec<String>>,
    rivals: OnceCell<Vec<Rival>>,
    pub requests: OnceCell<Vec<AppRequest>>,
    apps: OnceCell<Vec<AppRow>>,
    app_links: OnceCell<Vec<AppLinkRow>>,
    icons: std::cell::RefCell<std::collections::HashMap<String, Option<xen::Picture>>>,
    pub heard: super::seek::Heard,
}
fn matching_links(app: &App) -> Vec<&AppLinkRow> {
    let rows = (app.view.app_links).get_or_init(|| app.backend.app_links());
    let matches = |d: &&AppLinkRow| {
        let words = [&*d.label, &d.package, &d.device_name, &d.service];
        matches_search(&app.query, &words, true, None)
    };
    rows.iter().filter(matches).collect()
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
            self.hero(true, &phones, &guests);
            self.requests();
            self.app_requests();
            if self.app.desk.is_some() {
                self.group([(
                    t!("+   Add device"),
                    Action::Edit(Field::Add, String::new()),
                    false,
                )]);
            }
        } else {
            self.heading(t!("This phone"), t!("Device"));
            if !self.app.arranging && self.sought_on_phone() {
                return;
            }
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
                self.section(t!("Hidden"));
                for card in hidden {
                    let r = self.row(48.).inset(0., 4.);
                    self.label(r.at(0., 0., r.w - 110., r.h), card.name(), 15., self.p.ink);
                    self.button(
                        r.at(r.w - 100., 0., 100., r.h),
                        t!("Show"),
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
    pub fn arrangeable(
        &mut self,
        card: CardId,
        area: Area,
        main: bool,
        phones: &[crate::desktop::PhoneItem],
        guests: &[DeviceRow],
    ) {
        if self.app.arranging {
            let r = self.row(44.).inset(0., 3.);
            self.label(r.at(0., 0., 22., r.h), plain("⠿"), 18., self.p.muted);
            let pill = 96.;
            self.label(
                r.at(26., 0., (r.w - 26. - pill * 2. - 12.).max(0.), r.h),
                card.name(),
                14.,
                self.p.ink,
            );
            self.button(
                r.at(r.w - pill * 2. - 6., 0., pill, r.h),
                match area.other() {
                    Area::Connect => t!("To Connect"),
                    Area::Device => t!("To Device"),
                },
                Action::Arrange(card, 2),
                false,
            );
            self.button(
                r.at(r.w - pill, 0., pill, r.h),
                t!("Hide"),
                Action::Arrange(card, 0),
                false,
            );
        }
        match card {
            CardId::Service => self.service(),
            CardId::Host => self.host(),
            CardId::Phones => {
                self.known(phones, guests);
                if self.app.desk.is_some() && !main {
                    self.group([(
                        t!("+   Add device"),
                        Action::Edit(Field::Add, String::new()),
                        false,
                    )]);
                }
            }
            CardId::Identity => self.identity(),
            CardId::Appearance => self.appearance_card(),
            CardId::Languages => self.languages_card(),
            CardId::Background => self.background(),
            CardId::Network => self.network(),
            CardId::Updates => self.updates(),
            CardId::Extensions => self.extensions_card(),
            CardId::About => self.about_summary(),
            CardId::Risks => self.risks(),
            CardId::Credits => self.credits(),
            CardId::Notices => self.licences(),
        }
    }
    pub fn service(&mut self) {
        let b = &self.app.backend;
        self.section(t!("Privileged service"));
        self.known_as(t!("ADB, root, Shizuku, Stellar, wireless debugging"));
        if let Some(service) = self.app.view.service.get_or_init(|| b.service()) {
            self.paragraph(&service.runs_as, self.p.ok);
            self.text(plain(service.apis.join(" · ")));
            for client in &service.clients {
                let row = self.row(46.);
                self.app_picture(row.at(0., 4., 38., 38.), &client.package, &client.package);
                self.label(
                    row.at(48., 0., row.w - 133., 46.),
                    plain(&client.package),
                    13.,
                    self.p.ink,
                );
                self.label(
                    row.at(row.w - 82., 0., 82., 46.),
                    plain(&client.api),
                    12.,
                    self.p.muted,
                );
            }
            self.group([
                (
                    t!("Restart"),
                    Action::Start(StartMethod::Restart).confirm(t!("Restart the active service?")),
                    false,
                ),
                (
                    t!("Stop"),
                    Action::StopService.confirm(t!("Stop the privileged service?")),
                    false,
                ),
            ]);
        } else if b.service_starting() {
            self.text(t!("Starting…"));
        } else {
            if b.adb_paired() {
                self.text(t!(
                    "Wireless debugging · Paired. Start while Wireless debugging is on."
                ));
                self.group([
                    (t!("Start"), Action::Start(StartMethod::Wireless), true),
                    (t!("Pair again"), Action::PairService, false),
                ]);
            } else {
                self.text(t!("Wireless debugging · Pair using the code in the system notification, then start while connected to Wi-Fi."));
                // A phone that still trusts this app's key starts without pairing again, and marks it paired.
                self.group([
                    (t!("Pair this phone"), Action::PairService, true),
                    (t!("Start"), Action::Start(StartMethod::Wireless), false),
                ]);
            }
            if b.root_available() {
                self.group([(
                    t!("Start with root"),
                    Action::Start(StartMethod::Root)
                        .confirm(t!("Ask your root manager to start the service?")),
                    false,
                )]);
            }
            let command = b.service_command();
            if !command.is_empty() {
                self.group([(t!("Copy start command"), Action::Copy(command), false)]);
            }
        }
        if let Some(progress) = b.start_progress() {
            self.text(&progress);
        }
        let rivals = self.app.view.rivals.get_or_init(|| b.rivals());
        if !rivals.is_empty() {
            for rival in rivals {
                self.text(plain(&rival.name));
            }
            self.group([(
                t!("Stop conflicting services"),
                Action::StopRivals.confirm(t!("Ask the system to stop the listed services?")),
                false,
            )]);
        }
        for manager in self
            .app
            .view
            .managers
            .get_or_init(|| b.installed_managers())
        {
            self.group([(plain(manager), Action::OpenManager(manager.clone()), false)]);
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
            self.section(t!("Waiting for approval"));
            let row = self.row(52.);
            self.app_picture(row.at(0., 4., 44., 44.), &req.package, &req.label);
            xen::Label::new(&req.label, 16., self.p.ink)
                .shrink_to_fit(11.)
                .paint(self.s, row.at(54., 0., row.w - 54., 52.));
            self.text(plain(&req.package));
            if let Some(place) = &req.place {
                self.text(place);
            }
            self.text(plain(&req.signed_by));
            self.text(plain(req.apis.join(" · ")));
            self.group([
                (t!("Deny"), Action::Dismiss(req.id.clone()), false),
                (
                    t!("One hour"),
                    Action::Grant(req.id.clone(), Allow::OneHour),
                    false,
                ),
                (
                    t!("Always"),
                    Action::Grant(req.id.clone(), Allow::Always)
                        .confirm(t!("Allow {label} without an expiry?", label = &req.label)),
                    false,
                ),
            ]);
        }
    }
    pub fn access(&mut self) {
        self.heading(t!("Permissions"), t!("Access"));
        self.notice_history();
        self.requests();
        self.app_requests();
        let app = self.app;
        let b = &app.backend;
        self.group([
            (
                t!("Computers"),
                Action::Access(AccessTab::Computers),
                app.access == AccessTab::Computers,
            ),
            (
                t!("Apps"),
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
                    t!("Search…").into()
                } else {
                    plain(&app.query)
                },
                Action::Edit(Field::Search, app.query.clone()),
                false,
            )]);
        }
        if app.access == AccessTab::Computers {
            let mut rows = b.devices();
            rows.retain(|d| {
                let words = [&d.who, &d.id.0, &*self.say(&d.left)];
                matches_search(&app.query, &words, d.always, d.seconds_left)
            });
            app.sort.apply(
                &mut rows,
                |d| d.who.to_lowercase(),
                |d| d.seconds_left,
                |d| d.since,
            );
            if rows.is_empty() {
                self.text(t!("No matching computers."));
            }
            for d in rows {
                let r = self.row(68.);
                self.avatar(r.at(0., 10., 46., 46.), d.face.as_ref(), "");
                self.label(
                    r.at(56., 6., r.w - 150., 26.),
                    plain(&d.who),
                    15.,
                    self.p.ink,
                );
                self.label(r.at(56., 32., r.w - 150., 26.), &d.left, 13., self.p.muted);
                self.button(
                    r.at(r.w - 90., 10., 90., 44.),
                    t!("Revoke"),
                    Action::Revoke(d.id).confirm(t!("Revoke access for {who}?", who = &d.who)),
                    false,
                );
            }
        } else {
            let mut rows: Vec<_> = app.view.apps.get_or_init(|| b.apps()).iter().collect();
            rows.retain(|d| {
                let place = d.place.as_ref().map(|place| self.say(place));
                let words = [
                    &*d.label,
                    &d.package,
                    place.as_deref().unwrap_or_default(),
                    &d.apis.join(" "),
                    &self.say(&d.left),
                ];
                matches_search(&app.query, &words, d.always, d.seconds_left)
            });
            app.sort.apply(
                &mut rows,
                |d| d.label.to_lowercase(),
                |d| d.seconds_left,
                |d| d.since,
            );
            let links = matching_links(app);
            if rows.is_empty() && links.is_empty() {
                self.text(t!("No matching apps."));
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
                    t!("Revoke"),
                    Action::RevokeApp(d.id.clone())
                        .confirm(t!("Revoke access for {label}?", label = &d.label)),
                    false,
                );
                self.text(plain(&d.package));
                let place = d.place.as_ref().map(|place| self.say(place));
                let about: Vec<_> = place.iter().chain(&d.apis).map(String::as_str).collect();
                self.text(plain(about.join(" · ")));
            }
            let (offered, reached) = links.into_iter().partition(|d| d.offered);
            self.app_links(t!("Apps that reach your devices"), reached);
            self.app_links(t!("Apps your devices reach"), offered);
        }
    }
    /// What apps may open on other devices, or these in them: rights of their own, which say nothing about this phone's
    /// privileged service.
    fn app_links(&mut self, title: Sentence, rows: Vec<&AppLinkRow>) {
        if rows.is_empty() {
            return;
        }
        self.section(title);
        for d in rows {
            let r = self.row(60.);
            self.app_picture(r.at(0., 8., 44., 44.), &d.package, &d.label);
            xen::Label::new(&d.label, 15., self.p.ink)
                .shrink_to_fit(10.)
                .paint(self.s, r.at(54., 2., r.w - 152., 27.));
            self.label(
                r.at(54., 29., r.w - 152., 25.),
                match d.offered {
                    _ if d.everywhere => t!("{service}, all your devices", service = &d.service),
                    true => t!(
                        "{service}, from {device}",
                        service = &d.service,
                        device = &d.device_name
                    ),
                    false => t!(
                        "{service} on {device}",
                        service = &d.service,
                        device = &d.device_name
                    ),
                },
                13.,
                self.p.muted,
            );
            self.button(
                r.at(r.w - 90., 7., 90., 44.),
                t!("Revoke"),
                Action::RevokeAppLink(d.clone())
                    .confirm(t!("Revoke access for {label}?", label = &d.label)),
                false,
            );
            self.text(plain(&d.package));
        }
    }
    pub fn activity(&mut self) {
        let b = &self.app.backend;
        let diagnostics = self.app.page == Page::Diagnostics;
        self.heading(
            t!("This phone"),
            if diagnostics {
                t!("Diagnostics")
            } else {
                t!("Activity")
            },
        );
        let activity = (t!("Activity"), Action::Nav(Page::Activity), !diagnostics);
        let problems = (
            t!("Diagnostics"),
            Action::Nav(Page::Diagnostics),
            diagnostics,
        );
        if self.app.desk.as_ref().is_some_and(|d| {
            d.phones()
                .iter()
                .any(|phone| matches!(phone.link, PhoneLink::Open { .. }))
        }) {
            self.group([
                activity,
                problems,
                (t!("Terminal"), Action::Nav(Page::Terminal), false),
            ]);
        } else {
            self.group([activity, problems]);
        }
        let rows = if diagnostics {
            self.pair(t!("Host"), if b.host_on() { t!("On") } else { t!("Off") });
            self.pair(
                t!("Wireless pairing"),
                if b.adb_paired() {
                    t!("Paired")
                } else {
                    t!("Not paired")
                },
            );
            self.pair(
                t!("Root"),
                if b.root_available() {
                    t!("Available")
                } else {
                    t!("Unavailable")
                },
            );
            if let Some(s) = b.service() {
                self.pair(t!("Service"), &s.runs_as);
            }
            self.failures();
            self.section(t!("What went wrong for apps"));
            b.problems()
        } else {
            b.activity()
        };
        if rows.is_empty() {
            self.text(if diagnostics {
                t!("No problems reported.")
            } else {
                t!("No activity yet.")
            });
            return;
        }
        if !diagnostics {
            let r = self.row(46.);
            self.button(
                r.at(r.w - 138., 3., 138., 38.),
                t!("Clear app history"),
                Action::ClearActivity.confirm(t!(
                    "Clear app history? Pending requests and network activity will remain."
                )),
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
            let mut meta = format!("{} · {}", self.say(&row.who), self.say(&row.when));
            if row.count > 1 {
                meta.push_str(&format!(" · ×{}", row.count));
            }
            self.text(plain(meta));
            if let Some(detail) = &row.detail {
                self.text(detail);
            }
            self.y += 8.;
            let line = self.row(1.);
            self.s.quad(line, 0., self.p.line);
        }
    }
}
