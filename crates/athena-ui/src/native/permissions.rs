//! What the extensions may do, for one device at a time: the page where all of it stands together, and the parts of it that
//! the pages of the extensions show too.
//!
//! All of it is said by Athena: the commands are what is run and what the person agrees to. Beside them stands why the
//! extension wants them, as its author says it.
use super::{extensions::Extend, *};
use crate::extensions::{Extension, ExtensionRight, OpenedFor, Whose};
use athena_plugin_api::{Kind, manifest::Grant};
use xen::{Align, Label};

/// How many of the things they did are shown.
const MOST_SHOWN: usize = 60;

/// What the page lists them by.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum By {
    #[default]
    Extension,
    Device,
    /// What they did.
    Deed,
}

/// A device an extension may be for.
#[derive(Clone)]
struct Place {
    on: OpenedFor,
    kind: Kind,
    name: String,
}

impl Ui<'_> {
    /// This one, and those that are paired.
    fn places(&self) -> Vec<Place> {
        let kind = |computer: bool| match computer {
            true => Kind::Computer,
            false => Kind::Phone,
        };
        let here = Place {
            on: OpenedFor::Here,
            kind: kind(self.app.backend.is_computer()),
            name: self.say(self.own_name()),
        };
        let others = self.app.desk.as_ref().map(|desk| desk.phones());
        let others = others.unwrap_or_default().into_iter();
        let others = others.filter(|device| device.paired).map(|device| Place {
            on: OpenedFor::Device(device.key),
            kind: kind(device.computer),
            name: device.name,
        });
        std::iter::once(here).chain(others).collect()
    }

    /// What a device is called that a page is open for.
    pub(super) fn place_name(&self, on: &OpenedFor) -> Option<String> {
        let places = self.places().into_iter();
        places
            .filter(|place| place.on == *on)
            .map(|place| place.name)
            .next()
    }

    pub fn permissions(&mut self) {
        self.heading(t!("Nothing by itself"), t!("Permissions"));
        let Some(all) = self.app.backend.extensions() else {
            return;
        };
        self.text(t!(
            "An extension may do nothing until you allow it, for one device at a time. When you choose Ask, you see each command before it runs. What you turn off is refused from the next one on."
        ));
        let by = self.app.extended.by;
        self.choice(
            [
                (t!("By extension"), By::Extension),
                (t!("By device"), By::Device),
                (t!("What they did"), By::Deed),
            ]
            .map(|(title, one)| (title, Extend::By(one), one == by)),
        );
        let list = all.list();
        let places = self.places();
        match by {
            By::Deed => self.deeds(),
            _ if list.extensions.is_empty() => self.text(t!("There are no extensions here.")),
            By::Extension => {
                for one in &list.extensions {
                    self.section(plain(&one.name));
                    self.places_of(one, &places);
                }
            }
            By::Device => {
                for place in &places {
                    self.section(plain(&place.name));
                    let of_use = |one: &&Arc<Extension>| {
                        one.rights
                            .iter()
                            .any(|right| right.kinds.contains(&place.kind))
                    };
                    let mut given = false;
                    let mut any = false;
                    for one in list.extensions.iter().filter(of_use) {
                        self.grants(one, place, &one.name, false);
                        given |= one
                            .rights
                            .iter()
                            .any(|right| right.grant(&place.on).is_some());
                        any = true;
                    }
                    if !any {
                        self.text(t!("No extension asks for anything here."));
                    }
                    if given {
                        let all = Extend::TakeBack(Whose::Device(place.on.clone()));
                        let sure = t!(
                            "{device}: take back everything the extensions may do here?",
                            device = &place.name
                        );
                        self.group([(
                            t!("Take everything back"),
                            Action::Extend(all).confirm(sure),
                            false,
                        )]);
                    }
                }
            }
        }
    }

    /// What one may do on each of these devices that it has something to do on.
    fn places_of(&mut self, one: &Extension, places: &[Place]) {
        if one.rights.is_empty() {
            return self.text(t!("It asks for nothing: it can only show its own pages."));
        }
        let of_use = |place: &&Place| {
            let mut rights = one.rights.iter();
            rights.any(|right| right.kinds.contains(&place.kind))
        };
        let mut any = false;
        for place in places.iter().filter(of_use) {
            self.grants(one, place, &place.name, false);
            any = true;
        }
        if !any {
            self.text(t!("You have no device it is for."));
        }
        if one.rights.iter().any(|right| !right.given.is_empty()) {
            let all = Extend::TakeBack(Whose::Extension(one.id.clone()));
            let sure = t!("Take back everything {name} may do?", name = &one.name);
            self.group([(
                t!("Take everything back"),
                Action::Extend(all).confirm(sure),
                false,
            )]);
        }
    }

    /// The same on the page of the extension.
    pub(super) fn what_it_may(&mut self, one: &Extension) {
        let places = self.places();
        self.places_of(one, &places);
    }

    /// On a page that is open: what it is not allowed yet. All of it when that is everything, for then the page has nothing to
    /// show; else a line that leads to it.
    pub(super) fn not_allowed_yet(&mut self, one: &Extension, on: &OpenedFor) {
        let Some(place) = self.places().into_iter().find(|place| place.on == *on) else {
            return;
        };
        let asked = || {
            let rights = one.rights.iter();
            rights.filter(|right| right.kinds.contains(&place.kind))
        };
        if asked().all(|right| right.grant(on).is_some()) {
            return;
        }
        let none = asked().all(|right| right.grant(on).is_none());
        if none {
            self.text(t!(
                "{device}: {name} may do nothing here until you allow it.",
                name = &one.name,
                device = &place.name
            ));
        }
        let title = self.say(t!("What it may do"));
        self.grants(one, &place, &title, none);
        self.y += 6.;
    }

    /// A line that says how much one may do on a device, and when it is pressed, or `open`, each right under it.
    fn grants(&mut self, one: &Extension, place: &Place, title: &str, open: bool) {
        let asked = || {
            let rights = one.rights.iter();
            rights.filter(|right| right.kinds.contains(&place.kind))
        };
        let given = asked()
            .filter(|right| right.grant(&place.on).is_some())
            .count();
        let this = (one.id.clone(), place.on.clone());
        let unfolded = open || self.app.extended.unfolded.as_ref() == Some(&this);
        let r = self.row(50.).inset(0., 2.);
        let (p, half) = (self.p, (r.w - 60.) / 2.);
        if open {
            self.s.quad(r, 8., p.card);
        } else {
            let press = if unfolded { None } else { Some(this) };
            self.surface(r, Action::Extend(Extend::Unfold(press)), p.card);
            let mark = if unfolded { "" } else { "" };
            self.icon(r.at(r.w - 38., (r.h - 32.) / 2., 28., 32.), mark, p.muted);
        }
        self.label(r.at(14., 0., half, r.h), plain(title), 14., p.ink);
        let state = match given {
            0 => t!("Nothing allowed"),
            _ => t!(
                "{given} of {all} allowed",
                given = given,
                all = asked().count()
            ),
        };
        let ink = if given == 0 { p.muted } else { p.gold };
        Label::new(&self.say(state), 13., ink)
            .align(Align::End)
            .paint(self.s, r.at(14. + half, 0., half, r.h));
        if unfolded {
            for right in asked() {
                self.right(one, right, &place.on);
            }
            self.y += 6.;
        }
    }

    /// A right: what is run with it, why it is asked for, and how the person gives it.
    fn right(&mut self, one: &Extension, right: &ExtensionRight, on: &OpenedFor) {
        self.asks_for(one, right);
        let now = right.grant(on);
        self.choice(
            [
                (t!("Off"), None),
                (t!("Ask"), Some(Grant::Ask)),
                (t!("Allow"), Some(Grant::Always)),
            ]
            .map(|(title, grant)| {
                let allow = Extend::Allow(one.id.clone(), right.id.clone(), on.clone(), grant);
                (title, allow, grant == now)
            }),
        );
    }

    /// What is run with a right, and why it is asked for.
    pub(super) fn asks_for(&mut self, one: &Extension, right: &ExtensionRight) {
        self.y += 6.;
        // The gaps are named for whoever makes an extension. Whoever allows one reads what may stand there.
        let gaps = [
            ("{word}", t!("‹a name›")),
            ("{number}", t!("‹a number›")),
            ("{any}", t!("‹anything›")),
        ]
        .map(|(gap, said)| (gap, self.say(said)));
        for command in &right.commands {
            let words = command.split(' ').map(|word| {
                let gap = gaps.iter().find(|(gap, _)| *gap == word);
                gap.map_or(word, |(_, said)| said)
            });
            let words: Vec<_> = words.collect();
            self.command(&words.join(" "));
        }
        if right.all {
            self.paragraph(
                t!("The extension itself chooses what this does. It may reach everything there is on the device: files, accounts, other apps."),
                self.p.danger,
            );
        }
        self.text(t!("{name} says: {why}", name = &one.name, why = &right.why));
    }

    /// Buttons beside each other, one of which is how it is now.
    fn choice<const N: usize>(&mut self, options: [(Sentence, Extend, bool); N]) {
        let titles: Vec<_> = options.iter().map(|(title, ..)| self.say(title)).collect();
        let r = self.row(48.).inset(0., 4.);
        let places = self.beside(r, 6., &titles);
        for ((r, title), (_, does, now)) in places.into_iter().zip(&titles).zip(options) {
            self.button(r, plain(title), Action::Extend(does), now);
        }
    }

    /// A command in the letters of a terminal, on as many lines as it needs. Every letter of it is there.
    pub(super) fn command(&mut self, text: &str) {
        let size = 13. * self.s.text_scale;
        let face = self.app.assets.mono(self.app.font);
        let width = |ui: &Self, text: &str| match &face {
            Some(face) => face.width(text, size),
            None => Label::new(text, size, 0).measure_in(ui.s).width,
        };
        let room = (self.area.w - 24.).max(20.);
        let (mut lines, mut line, mut wide) = (Vec::new(), String::new(), 0.);
        for c in text.chars() {
            let own = width(self, c.encode_utf8(&mut [0; 4]));
            if wide + own > room && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                wide = 0.;
            }
            line.push(c);
            wide += own;
        }
        lines.push(line);
        let high = 20. * self.s.text_scale;
        let r = self.row(high * lines.len() as f32 + 12.).inset(0., 2.);
        self.s.quad(r, 6., self.p.card);
        for (at, line) in lines.iter().enumerate() {
            let place = r.at(12., 4. + at as f32 * high, r.w - 24., high);
            match &face {
                Some(face) => face.paint(self.s, place, size, self.p.ink, line),
                None => self.label(place, plain(line), 13., self.p.ink),
            }
        }
    }

    /// What the extensions did, the last of it first.
    fn deeds(&mut self) {
        let all = self.app.backend.extensions();
        let did = all.map(|all| all.deeds(MOST_SHOWN)).unwrap_or_default();
        if did.is_empty() {
            return self.text(t!("They did nothing yet."));
        }
        for deed in did {
            self.y += 6.;
            self.command(&deed.command);
            let on = deed.on.unwrap_or_else(|| self.say(self.own_name()));
            let about = [deed.name, on, self.say(deed.when)].join(" · ");
            let r = self.row(24. * self.s.text_scale);
            let end = self.say(deed.end.0);
            let ink = if deed.end.1 {
                self.p.muted
            } else {
                self.p.danger
            };
            self.label(
                r.at(0., 0., r.w * 0.7, r.h),
                plain(about),
                12.,
                self.p.muted,
            );
            Label::new(&end, 12., ink)
                .align(Align::End)
                .paint(self.s, r.at(r.w * 0.7, 0., r.w * 0.3, r.h));
        }
    }

    /// What an extension is about to do, for the person to say whether it may. It stands in place of the page, so that
    /// nothing the extension wrote is beside it.
    pub(super) fn asked(&mut self, one: &Extension, on: &OpenedFor, command: &str) {
        let device = self.place_name(on).unwrap_or_default();
        self.section(t!("May it do this?"));
        self.paragraph(
            t!(
                "{device}: {name} is about to run this",
                name = &one.name,
                device = device
            ),
            self.p.ink,
        );
        self.command(command);
        self.y += 8.;
        self.group([
            (
                t!("Do not run it"),
                Action::Extend(Extend::Answer(false)),
                false,
            ),
            (t!("Run it"), Action::Extend(Extend::Answer(true)), true),
        ]);
    }
}
