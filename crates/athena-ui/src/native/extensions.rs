//! The extensions: which there are, what each may do, and the page of one that is open.
//!
//! A page of an extension is drawn as Athena's own are, so nothing on it can look like something else. Whatever Athena itself
//! says there, as what the extension may do, stands above what the extension says, apart from it.
use super::{permissions::By, *};
use crate::extensions::{Extension, Offered, OpenedFor, OpenedPage, Whose};
use athena_api::Said;
use athena_plugin_api::{
    Call, Kind,
    manifest::Grant,
    screen::{Button, Does, Look, Part, Piece, Shown, Tone},
};
use std::sync::Arc;
use xen::{Align, Label, Picture};

#[cfg(test)]
mod tests;

/// How long something may take before it is said that it is under way.
const PATIENCE: Duration = Duration::from_millis(400);
/// The most pictures that are kept ready to be drawn.
const MOST_PICTURES: usize = 8;

/// What a person does about the extensions.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Extend {
    Choose,
    Decline,
    /// The next page of what is read before one is installed, or the one before.
    Read(usize),
    /// The person agreed to the one with this digest.
    Install(String),
    /// Look at one.
    Show(String),
    /// Give a right for a device, or take it back.
    Allow(String, String, OpenedFor, Option<Grant>),
    TakeBack(Whose),
    /// Show what an extension may do on a device, and nothing else of the kind.
    Unfold(Option<(String, OpenedFor)>),
    By(By),
    Remove(String),
    Open(String, String, OpenedFor),
    Again,
    /// Whether the page may do what it asks about.
    Answer(bool),
    Tell(Call),
    Save(String, Piece),
}

/// What the window keeps of them while it shows them.
#[derive(Default)]
pub(super) struct Extended {
    /// The one that is looked at. None while a file is offered.
    shown: Option<String>,
    /// How far the person read about the one that is offered.
    read: usize,
    /// The extension and the device whose rights are shown.
    pub(super) unfolded: Option<(String, OpenedFor)>,
    /// What the page of all permissions lists them by.
    pub(super) by: By,
    /// Where the page of an extension was opened from.
    from: Option<Page>,
    /// What the person wrote on that page, by the names of the fields.
    written: std::collections::HashMap<String, String>,
    pictures: std::cell::RefCell<Vec<Prepared>>,
}

/// A picture that is ready to be drawn, and the bytes it was made of.
struct Prepared {
    of: Arc<[u8]>,
    piece: Piece,
    picture: Picture,
}

impl App {
    pub(super) fn extend(&mut self, step: Extend) -> Result<(), Sentence> {
        let b = self.backend.clone();
        let Some(all) = b.extensions() else {
            return Err(t!("There are no extensions here."));
        };
        match step {
            Extend::Choose => {
                self.extended.shown = None;
                all.choose();
            }
            Extend::Decline => {
                all.decline();
                self.go(Page::Extensions);
            }
            Extend::Read(page) => {
                self.extended.read = page;
                self.view = Default::default();
            }
            Extend::Install(agreed) => {
                let offered = all.offered();
                all.install(&agreed)?;
                if let Some(Offered::Extension { extension, .. }) = offered {
                    self.extended.shown = Some(extension.id.clone());
                    self.go(Page::Extension);
                }
            }
            Extend::Show(id) => {
                self.extended.shown = Some(id);
                self.go(Page::Extension);
            }
            Extend::Allow(id, right, on, grant) => {
                let open = all.opened().filter(|_| self.page == Page::Opened);
                all.allow(&id, &right, &on, grant)?;
                // It looks again at what it was refused before.
                if let Some(page) = open {
                    self.open_again(&page)?;
                }
            }
            Extend::TakeBack(whose) => all.take_back(&whose)?,
            Extend::Unfold(this) => self.extended.unfolded = this,
            Extend::By(by) => {
                self.extended.by = by;
                self.view = Default::default();
            }
            Extend::Answer(yes) => all.answer(yes),
            Extend::Remove(id) => {
                all.remove(&id)?;
                self.go(Page::Extensions);
            }
            Extend::Open(id, page, on) => {
                all.open(&id, &page, on)?;
                self.extended.written.clear();
                if self.page != Page::Opened {
                    self.extended.from = Some(self.page);
                }
                self.go(Page::Opened);
            }
            Extend::Again => {
                if let Some(page) = all.opened() {
                    self.open_again(&page)?;
                }
            }
            Extend::Tell(call) => all.tell(call),
            Extend::Save(name, file) => all.save(&name, file),
        }
        Ok(())
    }

    fn open_again(&mut self, page: &OpenedPage) -> Result<(), Sentence> {
        self.field = None;
        self.extended.written.clear();
        let all = self.backend.clone();
        let Some(all) = all.extensions() else {
            return Ok(());
        };
        all.open(&page.extension.id, &page.page, page.on.clone())
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn preview_offered(&mut self, page: usize) {
        self.go(Page::Extensions);
        self.look_at_offer();
        self.apply(Action::Extend(Extend::Read(page)));
    }

    /// With what one of them may do on a device open.
    #[cfg(not(target_os = "android"))]
    pub(super) fn preview_permissions(&mut self) {
        self.go(Page::Permissions);
        let list = self.backend.extensions().map(|all| all.list());
        let first = list.and_then(|list| {
            let one = list.extensions.first()?;
            let (on, _) = one.rights.first()?.given.first()?;
            Some((one.id.clone(), on.clone()))
        });
        self.apply(Action::Extend(Extend::Unfold(first)));
    }

    /// Waits until the page is done with each thing, or asks.
    #[cfg(not(target_os = "android"))]
    pub(super) fn preview_opened(
        &mut self,
        id: String,
        page: String,
        device: Option<String>,
        calls: Vec<Call>,
    ) {
        let on = device.map_or(OpenedFor::Here, OpenedFor::Device);
        let b = self.backend.clone();
        let rest = || {
            let busy = || {
                let page = b.extensions()?.opened()?;
                page.busy.filter(|_| page.question.is_none())
            };
            for _ in 0..1000 {
                if busy().is_none() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        self.apply(Action::Extend(Extend::Open(id, page, on)));
        rest();
        for call in calls {
            self.apply(Action::Extend(Extend::Tell(call)));
            rest();
        }
    }

    /// A file the person chose is there: it is shown, wherever they are now.
    pub(super) fn look_at_offer(&mut self) {
        let offered = self.backend.extensions().and_then(|all| all.offered());
        let Some(Offered::Extension { .. }) = offered else {
            return;
        };
        if self.page == Page::Extensions {
            self.extended.shown = None;
            self.extended.read = 0;
            self.go(Page::Extension);
        }
    }

    /// The page of an extension is left: it ends.
    pub(super) fn leave_extension(&mut self, for_page: Page) {
        if self.page == Page::Opened && for_page != Page::Opened {
            if let Some(all) = self.backend.extensions() {
                all.close();
            }
            self.extended.written.clear();
            self.extended.pictures.borrow_mut().clear();
        }
    }

    /// Back, on a page about the extensions. None on any other.
    pub(super) fn back_from_extension(&mut self) -> Option<()> {
        match self.page {
            Page::Opened => {
                let all = self.backend.clone();
                let all = all.extensions()?;
                let within = all
                    .opened()
                    .and_then(|page| page.shown)
                    .is_some_and(|shown| shown.screen.back);
                if within {
                    all.tell(Call::Back);
                } else {
                    self.go(self.extended.from.unwrap_or(Page::Extensions));
                }
            }
            Page::Extension => {
                if self.extended.shown.is_none()
                    && let Some(all) = self.backend.extensions()
                {
                    if self.extended.read > 0 {
                        self.extended.read -= 1;
                        self.view = Default::default();
                        return Some(());
                    }
                    all.decline();
                }
                self.go(Page::Extensions);
            }
            Page::Extensions | Page::Permissions if !self.backend.is_computer() => {
                self.go(Page::Device);
            }
            _ => return None,
        }
        Some(())
    }

    /// Something was written in a field of the page.
    pub(super) fn write_extension(&mut self) {
        if let Some((Field::Extension(id), editor)) = &self.field {
            let (id, text) = (id.clone(), editor.text().to_owned());
            self.extended.written.insert(id.clone(), text.clone());
            if let Some(all) = self.backend.extensions() {
                all.tell(Call::Written { id, text });
            }
        }
    }
}

impl Ui<'_> {
    /// The pages that can be opened for a device of this kind, each with the extension it is of.
    pub(super) fn pages_for(&self, kind: Kind) -> Vec<(String, String, String)> {
        let all = self.app.backend.extensions();
        let list = all.map(|all| all.list()).unwrap_or_default();
        let mut pages = Vec::new();
        for one in &list.extensions {
            for page in one.pages.iter().filter(|page| page.kinds.contains(&kind)) {
                pages.push((page.title.clone(), one.id.clone(), page.id.clone()));
            }
        }
        pages
    }

    /// The card on the phone that leads to them.
    pub(super) fn extensions_card(&mut self) {
        let Some(all) = self.app.backend.extensions() else {
            return;
        };
        self.section(t!("Extensions"));
        let count = all.list().extensions.len();
        self.text(match count {
            0 => t!("Pages for your devices that others make."),
            _ => t!("{count} extension", "{count} extensions", count = count),
        });
        self.group([
            (t!("Extensions…"), Action::Nav(Page::Extensions), false),
            (t!("Permissions…"), Action::Nav(Page::Permissions), false),
        ]);
    }

    pub fn extensions(&mut self) {
        self.heading(t!("Pages others make"), t!("Extensions"));
        let Some(all) = self.app.backend.extensions() else {
            return;
        };
        self.text(t!(
            "An extension adds pages for your devices. It runs apart from Athena, and does only what you allow."
        ));
        let r = self.row(52.).inset(0., 4.);
        let wide = r.w.min(210.);
        self.button(
            r.at(0., 0., wide, r.h),
            t!("+   Add an extension"),
            Action::Extend(Extend::Choose),
            true,
        );
        if let Some(Offered::Refused(why)) = all.offered() {
            self.paragraph(why, self.p.danger);
        }
        let list = all.list();
        if list.extensions.is_empty() && list.broken.is_empty() {
            self.y += 8.;
            self.text(t!("None yet. An extension is a file that ends in .wasm."));
        }
        self.y += 8.;
        for one in &list.extensions {
            let r = self.row(80.).inset(0., 3.);
            self.surface(r, Action::Extend(Extend::Show(one.id.clone())), self.p.card);
            self.extension_picture(r.at(14., 15., 44., 44.), one);
            self.label(
                r.at(72., 12., r.w - 116., 26.),
                plain(&one.name),
                16.,
                self.p.ink,
            );
            Label::new(&one.summary, 13., self.p.muted)
                .paint(self.s, r.at(72., 38., r.w - 116., 24.));
            self.icon(r.at(r.w - 40., 15., 28., 44.), "", self.p.muted);
        }
        for (id, why) in &list.broken {
            let r = self.row(64.);
            self.label(r.at(0., 4., r.w - 110., 26.), plain(id), 14., self.p.ink);
            self.label(r.at(0., 30., r.w - 110., 26.), why, 12., self.p.danger);
            self.button(
                r.at(r.w - 100., 10., 100., 44.),
                t!("Remove"),
                Action::Extend(Extend::Remove(id.clone())).confirm(t!("Remove {name}?", name = id)),
                false,
            );
        }
    }

    fn extension_picture(&mut self, r: Rect, one: &Extension) {
        let picture = one.picture.as_ref().and_then(|face| {
            let whole = Piece {
                at: 0,
                length: face.rgba.len() as u32,
            };
            self.prepared(&face.rgba, whole, face.side, face.side)
        });
        match picture {
            Some(picture) => picture.paint(self.s, r),
            None => {
                self.s.quad(r, 10., self.p.selected);
                self.icon(r, Page::Extensions.icon(), self.p.gold);
            }
        }
    }

    /// A picture out of these bytes, ready to be drawn. It is made once.
    fn prepared(
        &self,
        bytes: &Arc<[u8]>,
        piece: Piece,
        width: u32,
        height: u32,
    ) -> Option<Picture> {
        let mut kept = self.app.extended.pictures.borrow_mut();
        let same = |one: &&Prepared| Arc::ptr_eq(&one.of, bytes) && one.piece == piece;
        if let Some(one) = kept.iter().find(same) {
            return Some(one.picture.clone());
        }
        let pixels = bytes
            .get(piece.at as usize..)?
            .get(..piece.length as usize)?;
        let picture = Picture::rgba(width, height, pixels.to_vec())?;
        if kept.len() >= MOST_PICTURES {
            kept.remove(0);
        }
        let (of, ready) = (bytes.clone(), picture.clone());
        kept.push(Prepared {
            of,
            piece,
            picture: ready,
        });
        Some(picture)
    }

    /// One extension: what it is, what it adds and what it may do. Or one that is offered, before it is installed.
    pub fn extension(&mut self) {
        let Some(all) = self.app.backend.extensions() else {
            return;
        };
        let (one, offered) = match &self.app.extended.shown {
            Some(id) => {
                let list = all.list();
                match list.extensions.iter().find(|one| one.id == *id) {
                    Some(one) => (one.clone(), None),
                    None => return self.text(t!("It is not installed any more.")),
                }
            }
            None => match all.offered() {
                Some(Offered::Extension {
                    extension,
                    instead_of,
                }) => (extension, Some(instead_of)),
                Some(Offered::Refused(why)) => return self.paragraph(why, self.p.danger),
                None => return,
            },
        };
        let r = self.row(76.);
        self.extension_picture(r.at(0., 10., 56., 56.), &one);
        let size = 27. * self.s.text_scale;
        self.app.assets.serif.paint(
            self.s,
            r.at(72., 4., r.w - 72., size.max(40.)),
            size,
            self.p.ink,
            &one.name,
        );
        let about = format!("{} · {}", one.version, one.author);
        self.label(
            r.at(72., 42., r.w - 72., 24.),
            plain(about),
            13.,
            self.p.muted,
        );
        if let Some(instead_of) = offered {
            return self.offered(&one, instead_of);
        }
        self.paragraph(plain(&one.summary), self.p.ink);

        self.section(t!("Pages"));
        for page in &one.pages {
            self.openings(&one, page);
        }

        self.section(t!("What it may do"));
        self.what_it_may(&one);

        self.section(t!("Notice"));
        self.paragraph(plain(&one.notice.explains), self.p.ink);
        self.text(plain(&one.notice.changes));
        self.section(t!("About it"));
        self.pair(t!("Licence"), plain(&one.licence.name));
        self.pair(t!("Its name among extensions"), plain(&one.id));
        let remove = Action::Extend(Extend::Remove(one.id.clone())).confirm(t!(
            "Remove {name}, and everything it kept?",
            name = &one.name
        ));
        let licence = (
            t!("Licence  ↗"),
            Action::Url(one.licence.link.clone()),
            false,
        );
        match &one.source {
            Some(source) => self.group([
                licence,
                (t!("Source  ↗"), Action::Url(source.clone()), false),
                (t!("Remove"), remove, false),
            ]),
            None => self.group([licence, (t!("Remove"), remove, false)]),
        }
    }

    /// What is read before one is installed, a page at a time: what it is, its licence, and its notice with what it will ask
    /// for. It is installed from the last one and from nowhere else.
    fn offered(&mut self, one: &Extension, instead_of: Option<String>) {
        const PAGES: usize = 3;
        let read = self.app.extended.read.min(PAGES - 1);
        self.text(t!("Page {page} of {all}", page = read + 1, all = PAGES));
        match read {
            0 => {
                self.paragraph(plain(&one.summary), self.p.ink);
                self.section(t!("Before you install it"));
                self.paragraph(
                    t!("Nobody but whoever made it vouches for it. Install it if you know where the file is from."),
                    self.p.gold,
                );
                if let Some(version) = instead_of {
                    self.text(t!(
                        "It takes the place of version {version}, and gets what that one kept. What that one was allowed is taken back.",
                        version = version
                    ));
                }
                self.section(t!("Pages"));
                for page in &one.pages {
                    let kind = |kind: &Kind| {
                        self.say(match kind {
                            Kind::Phone => t!("Phones"),
                            Kind::Computer => t!("Computers"),
                        })
                    };
                    let kinds: Vec<_> = page.kinds.iter().map(kind).collect();
                    self.pair(plain(&page.title), plain(kinds.join(", ")));
                }
            }
            1 => {
                self.section(t!("Licence: {name}", name = &one.licence.name));
                self.paragraph(plain(&one.licence.explains), self.p.ink);
                self.section(t!("What changes for you"));
                self.paragraph(plain(&one.licence.changes), self.p.ink);
                let whole = Action::Url(one.licence.link.clone());
                self.group([(t!("The whole licence  ↗"), whole, false)]);
            }
            _ => {
                self.section(t!("Notice"));
                self.paragraph(plain(&one.notice.explains), self.p.ink);
                self.section(t!("What changes for you"));
                self.paragraph(plain(&one.notice.changes), self.p.ink);
                self.section(t!("What it will ask for"));
                match one.rights.is_empty() {
                    true => self.text(t!("It asks for nothing: it can only show its own pages.")),
                    false => self.text(t!(
                        "Installing it allows none of this. You allow it later, for one device at a time."
                    )),
                }
                for right in &one.rights {
                    self.asks_for(one, right);
                }
            }
        }
        self.y += 10.;
        let cancel = (t!("Cancel"), Action::Extend(Extend::Decline), false);
        let back = |to| (t!("Back"), Action::Extend(Extend::Read(to)), false);
        let next = (t!("Next"), Action::Extend(Extend::Read(read + 1)), true);
        match read {
            0 => self.group([cancel, next]),
            1 => self.group([cancel, back(0), next]),
            _ => {
                let install = Action::Extend(Extend::Install(one.digest.clone()));
                self.group([
                    cancel,
                    back(read - 1),
                    (t!("Accept and install"), install, true),
                ]);
            }
        }
    }

    /// A page, once for each device it can be opened for now.
    fn openings(&mut self, one: &Extension, page: &crate::extensions::ExtensionPage) {
        let open = |on| Action::Extend(Extend::Open(one.id.clone(), page.id.clone(), on));
        let mut found = Vec::new();
        if page.kinds.is_empty() {
            found.push((String::new(), open(OpenedFor::Nothing)));
        }
        let computer = self.app.backend.is_computer();
        let here = if computer {
            Kind::Computer
        } else {
            Kind::Phone
        };
        if page.kinds.contains(&here) {
            found.push((self.say(self.own_name()), open(OpenedFor::Here)));
        }
        let phones = self.app.desk.as_ref().map(|desk| desk.phones());
        for phone in phones.unwrap_or_default() {
            let kind = if phone.computer {
                Kind::Computer
            } else {
                Kind::Phone
            };
            let there = phone.paired && matches!(phone.link, PhoneLink::Open { .. });
            if there && page.kinds.contains(&kind) {
                found.push((phone.name, open(OpenedFor::Device(phone.key))));
            }
        }
        for (on, action) in &found {
            let r = self.row(50.).inset(0., 2.);
            self.surface(r, action.clone(), self.p.card);
            let half = (r.w - 60.) / 2.;
            self.label(
                r.at(14., 0., half, r.h),
                plain(&page.title),
                14.,
                self.p.ink,
            );
            Label::new(on, 13., self.p.muted)
                .align(Align::End)
                .paint(self.s, r.at(14. + half, 0., half, r.h));
            self.icon(
                r.at(r.w - 38., (r.h - 32.) / 2., 28., 32.),
                "",
                self.p.muted,
            );
        }
        if found.is_empty() {
            self.pair(plain(&page.title), t!("No device it is for is connected."));
        }
    }

    /// The page of an extension that is open.
    pub fn opened(&mut self) {
        let Some(page) = self.app.backend.extensions().and_then(|all| all.opened()) else {
            return self.text(t!("The page is closed."));
        };
        self.opened_head(&page);
        if let Some(command) = &page.question {
            return self.asked(&page.extension, &page.on, command);
        }
        self.not_allowed_yet(&page.extension, &page.on);
        if let Some(why) = &page.trouble {
            self.paragraph(why, self.p.danger);
        }
        if let Some(why) = &page.ended {
            self.paragraph(why, self.p.danger);
            self.group([(t!("Open again"), Action::Extend(Extend::Again), true)]);
        }
        if let Some(shown) = &page.shown {
            let live = page.ended.is_none();
            for part in &shown.screen.parts {
                self.part(shown, part, live);
            }
        }
    }

    fn opened_head(&mut self, page: &OpenedPage) {
        let title = page
            .shown
            .as_ref()
            .and_then(|shown| shown.screen.title.as_ref());
        let title = match &page.question {
            // Beside a question of Athena's stands nothing that the extension says now.
            Some(_) => page.extension.name.clone(),
            None => title.map_or_else(|| page.title.clone(), |title| self.say(title)),
        };
        let r = self.row(54.);
        let back = r.at(0., 5., 42., 44.);
        self.surface(back, Action::Back, self.p.bg);
        self.icon(back, "", self.p.gold);
        let on = self.place_name(&page.on);
        // A name as long as that of a package is made smaller before it is cut.
        let wide = r.w - 52.;
        let face = &self.app.assets.serif;
        let size = (25. * self.s.text_scale)
            .min(wide / face.width(&title, 1.).max(1.))
            .max(13.);
        face.paint(self.s, r.at(50., 2., wide, 32.), size, self.p.ink, &title);
        let since = page
            .busy
            .filter(|_| page.question.is_none())
            .map(|since| self.s.now().saturating_duration_since(since));
        let late = since.is_some_and(|since| since >= PATIENCE);
        if let Some(since) = since
            && !late
        {
            self.s.request_frame_in(PATIENCE - since);
        }
        let mut about = vec![page.extension.name.clone()];
        about.retain(|name| *name != title);
        about.extend(on);
        if late {
            about.push(self.say(t!("working…")));
        }
        let ink = if late { self.p.gold } else { self.p.muted };
        self.label(
            r.at(50., 32., wide, 20.),
            plain(about.join(" · ")),
            12.,
            ink,
        );
        self.y += 6.;
    }

    /// One thing an extension put on its page. When it is not `live` any more, nothing on it can be pressed.
    fn part(&mut self, shown: &Arc<Shown>, part: &Part, live: bool) {
        let p = self.p;
        match part {
            Part::Heading(text) => self.section(text),
            Part::Text(text) => self.text(text),
            Part::Note { tone, text } => {
                let ink = match tone {
                    Tone::Good => p.ok,
                    Tone::Warn => p.gold,
                    Tone::Bad => p.danger,
                };
                self.paragraph(text, ink);
            }
            Part::Pair { name, value } => self.fact(name, value, 34., [p.muted, p.ink]),
            Part::Meter {
                name,
                value,
                percent,
            } => {
                let r = self.row(50.);
                self.label(r.at(0., 0., r.w * 0.45, 30.), name, 14., p.muted);
                Label::new(&self.say(value), 14., p.ink)
                    .align(Align::End)
                    .paint(self.s, r.at(r.w * 0.45, 0., r.w * 0.55, 30.));
                let bar = r.at(0., 34., r.w, 5.);
                self.s.quad(bar, 2.5, p.line);
                let full = bar.w * f32::from(*percent) / 100.;
                if *percent > 0 {
                    self.s.quad(bar.at(0., 0., full.max(5.), 5.), 2.5, p.gold);
                }
            }
            Part::Row {
                title,
                detail,
                does,
            } => {
                let r = self
                    .row(if detail.is_some() { 56. } else { 46. })
                    .inset(0., 2.);
                if let Some(does) = does.as_ref().filter(|_| live) {
                    self.surface(r, action(does), p.card);
                } else {
                    self.s.quad(r, 8., p.card);
                }
                let wide = r.w - if does.is_some() { 48. } else { 24. };
                match detail {
                    Some(detail) => {
                        self.label(r.at(12., 5., wide, 24.), title, 14., p.ink);
                        self.label(r.at(12., 28., wide, 20.), detail, 12., p.muted);
                    }
                    None => self.label(r.at(12., 0., wide, r.h), title, 14., p.ink),
                }
                if does.is_some() {
                    self.icon(r.at(r.w - 34., (r.h - 32.) / 2., 28., 32.), "", p.muted);
                }
            }
            Part::Buttons(buttons) => self.buttons(buttons, live),
            Part::Switch { id, title, on } => {
                let call = Call::Turned {
                    id: id.clone(),
                    on: !on,
                };
                self.toggle(
                    title,
                    *on,
                    if live {
                        Action::Extend(Extend::Tell(call))
                    } else {
                        Action::Cancel
                    },
                );
            }
            Part::Choice {
                id,
                options,
                chosen,
            } => {
                let titles: Vec<_> = options
                    .iter()
                    .map(|option| self.say(&option.title))
                    .collect();
                let r = self.row(48.).inset(0., 4.);
                let places = self.beside(r, 6., &titles);
                for ((r, title), option) in places.into_iter().zip(&titles).zip(options) {
                    let call = Call::Chosen {
                        id: id.clone(),
                        option: option.id.clone(),
                    };
                    let action = if live {
                        Action::Extend(Extend::Tell(call))
                    } else {
                        Action::Cancel
                    };
                    self.button(r, plain(title), action, option.id == *chosen);
                }
            }
            Part::Field { id, title, text } => self.field(id, title, text),
            Part::Picture {
                width,
                height,
                rgba,
                ..
            } => {
                let Some(picture) = self.prepared(&shown.bytes, *rgba, *width, *height) else {
                    return;
                };
                let (width, height) = (*width as f32, *height as f32);
                // Never larger than it is, nor higher than a person sees at once.
                let scale = (self.area.w / width)
                    .min(self.app.viewport.max(240.) * 0.92 / height)
                    .min(1.);
                let r = self.row(height * scale + 8.);
                let (w, h) = (width * scale, height * scale);
                picture.paint(self.s, r.at((r.w - w) / 2., 4., w, h));
            }
        }
    }

    fn buttons(&mut self, buttons: &[Button], live: bool) {
        let titles: Vec<_> = buttons
            .iter()
            .map(|button| self.say(&button.title))
            .collect();
        let r = self.row(48.).inset(0., 4.);
        let places = self.beside(r, 6., &titles);
        for ((r, title), button) in places.into_iter().zip(&titles).zip(buttons) {
            let does = if live {
                action(&button.does)
            } else {
                Action::Cancel
            };
            match button.look {
                Look::Plain => self.button(r, plain(title), does, false),
                Look::Main => self.button(r, plain(title), does, true),
                Look::Danger => self.button_in(r, plain(title), does, false, Some(self.p.danger)),
            }
        }
    }

    /// A line to write in, which is an editor while it is written in.
    fn field(&mut self, id: &str, title: &Said, text: &str) {
        if let Some((Field::Extension(open), editor)) = self.inline.as_deref_mut()
            && open == id
        {
            let r = self.area.band(self.y, 48.).inset(0., 4.);
            self.y += 48.;
            self.s.quad(r, 10., self.p.gold);
            self.s.quad(r.inset(1., 1.), 9., self.p.card);
            editor.paint(
                self.s,
                r.inset(12., 2.),
                15.,
                self.p.ink,
                self.p.card,
                self.p.selected,
            );
            return;
        }
        let r = self.row(48.).inset(0., 4.);
        let written = self
            .app
            .extended
            .written
            .get(id)
            .map_or(text, String::as_str)
            .to_owned();
        self.surface(
            r,
            Action::Edit(Field::Extension(id.to_owned()), written.clone()),
            self.p.card,
        );
        let inside = r.inset(12., 0.);
        match written.as_str() {
            "" => self.label(inside, title, 14., self.p.muted),
            written => self.label(inside, plain(written), 14., self.p.ink),
        }
    }
}

/// What a press on it does here.
fn action(does: &Does) -> Action {
    match does {
        Does::Tell(what) => Action::Extend(Extend::Tell(Call::Pressed(what.clone()))),
        Does::Copy(text) => Action::Copy(text.clone()),
        Does::Save { name, file } => Action::Extend(Extend::Save(name.clone(), *file)),
    }
}
