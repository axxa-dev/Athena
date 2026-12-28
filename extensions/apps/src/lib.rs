//! The apps of a phone: what there is, how much room each takes, and what can be done about it.
mod phone;
#[cfg(test)]
mod tests;

use athena::{Button, Call, Choose, Does, Kind, Page, Part, Said, Screen, Tone, sentence, size};
use phone::{About, App, Which};
use std::collections::BTreeSet;

/// The name under which the order of the list is kept.
const LARGEST: &str = "largest-first";

struct Apps {
    which: Which,
    largest: bool,
    find: String,
    /// What there is of the chosen kind, by name. The error is why nobody knows.
    list: Result<Vec<App>, Said>,
    frozen: BTreeSet<String>,
    /// The one that is looked at.
    open: Option<About>,
    /// What came of what the person did last.
    said: Option<(Tone, Said)>,
}

athena::extension!(Apps);

impl Page for Apps {
    fn open(_: &str, _: Option<Kind>) -> Self {
        let mut apps = Self {
            which: Which::Added,
            largest: athena::kept(LARGEST).is_some(),
            find: String::new(),
            list: Ok(Vec::new()),
            frozen: BTreeSet::new(),
            open: None,
            said: None,
        };
        apps.look();
        apps
    }

    fn heard(&mut self, call: Call) {
        self.said = None;
        match call {
            Call::Chosen { option, .. } => {
                self.which = Which::of(&option);
                self.look();
            }
            Call::Turned { id, on } if id == LARGEST => {
                self.largest = on;
                // Not being able to keep it is no reason not to do it now.
                let _ = athena::keep(LARGEST, if on { b"yes" } else { b"" });
            }
            Call::Turned { on, .. } => self.freeze(on),
            Call::Written { text, .. } => self.find = text.trim().to_lowercase(),
            Call::Back => self.open = None,
            Call::Pressed(what) => match (what.split_once(':'), &self.open) {
                (Some(("open", name)), _) => match phone::about(name) {
                    Ok(about) => self.open = Some(about),
                    Err(why) => self.said = Some((Tone::Bad, why)),
                },
                (_, Some(app)) => {
                    let app = app.clone();
                    self.act(&what, &app);
                }
                _ => {}
            },
            Call::Open { .. } => {}
        }
    }

    fn screen(&self) -> Screen {
        let mut screen = match &self.open {
            Some(app) => self.one(app),
            None => self.all(),
        };
        if let Some((tone, text)) = self.said.clone() {
            screen.parts.insert(0, Part::Note { tone, text });
        }
        screen
    }
}

impl Apps {
    /// Asks the phone again for the list.
    fn look(&mut self) {
        self.list = phone::list(self.which);
        self.frozen = phone::frozen().unwrap_or_default();
    }

    fn freeze(&mut self, on: bool) {
        let Some(app) = self.open.clone() else { return };
        self.said = Some(match phone::freeze(&app.name, on) {
            Ok(()) => (
                Tone::Good,
                match on {
                    true => sentence!("{app} is frozen.", app = &app.name).into(),
                    false => sentence!("{app} can be used again.", app = &app.name).into(),
                },
            ),
            Err(why) => (Tone::Bad, why),
        });
        self.look();
    }

    fn act(&mut self, what: &str, app: &About) {
        let name = &app.name;
        let (done, words) = match what {
            "stop" => (
                phone::stop(name),
                sentence!("{app} is stopped.", app = name),
            ),
            "clear" => (
                phone::clear(name),
                sentence!("{app} is as if it was just installed.", app = name),
            ),
            "uninstall" => (
                phone::uninstall(name),
                sentence!("{app} is uninstalled.", app = name),
            ),
            _ => return,
        };
        self.said = Some(match done {
            Ok(()) => (Tone::Good, words.into()),
            Err(why) => (Tone::Bad, why),
        });
        self.look();
        // One that is gone cannot be looked at any more.
        self.open = phone::about(name)
            .ok()
            .filter(|_| what != "uninstall" || !matches!(self.said, Some((Tone::Good, _))));
    }

    fn all(&self) -> Screen {
        let which = [
            (Which::Added, sentence!("Installed")),
            (Which::System, sentence!("Part of the system")),
            (Which::Frozen, sentence!("Frozen")),
        ];
        let mut parts = vec![
            Part::Choice {
                id: "which".into(),
                options: which
                    .map(|(which, title)| Choose {
                        id: which.id().into(),
                        title: title.into(),
                    })
                    .into(),
                chosen: self.which.id().into(),
            },
            Part::Field {
                id: "find".into(),
                title: sentence!("Find an app").into(),
                text: String::new(),
            },
            Part::Switch {
                id: LARGEST.into(),
                title: sentence!("Largest first").into(),
                on: self.largest,
            },
        ];
        match &self.list {
            Err(why) => parts.push(Part::Note {
                tone: Tone::Bad,
                text: why.clone(),
            }),
            Ok(list) => {
                let mut found: Vec<&App> = list
                    .iter()
                    .filter(|app| app.name.to_lowercase().contains(&self.find))
                    .collect();
                if self.largest {
                    found.sort_by_key(|app| std::cmp::Reverse(app.size.unwrap_or(0)));
                }
                parts.push(Part::Heading(
                    sentence!("{count} app", "{count} apps", count = found.len()).into(),
                ));
                parts.extend(found.into_iter().map(|app| {
                    let frozen = self.which != Which::Frozen && self.frozen.contains(&app.name);
                    let room = app.size.map(size);
                    let detail = match (room, frozen) {
                        (Some(size), true) => Some(sentence!("{size}, frozen", size = size).into()),
                        (Some(size), false) => Some(size.into()),
                        (None, true) => Some(sentence!("frozen").into()),
                        (None, false) => None,
                    };
                    let open = Does::Tell(format!("open:{}", app.name));
                    Part::Row {
                        title: app.name.as_str().into(),
                        detail,
                        does: Some(open),
                    }
                }));
            }
        }
        Screen {
            parts,
            ..Screen::default()
        }
    }

    fn one(&self, app: &About) -> Screen {
        let name = &app.name;
        let tell = |what: &str| Does::Tell(what.into());
        let pair = |name: athena::Sentence, value: &str| Part::Pair {
            name: name.into(),
            value: value.into(),
        };
        let mut parts = Vec::new();
        let known = [
            (sentence!("Version"), &app.version),
            (sentence!("Installed on"), &app.installed),
            (sentence!("Updated on"), &app.updated),
            (sentence!("Made for Android API"), &app.target),
        ];
        parts.extend(
            known
                .into_iter()
                .filter(|(_, value)| !value.is_empty())
                .map(|(name, value)| pair(name, value)),
        );
        if let Some(room) = self
            .list
            .iter()
            .flatten()
            .find(|one| one.name == *name)
            .and_then(|one| one.room)
        {
            parts.push(Part::Heading(sentence!("Room it takes").into()));
            parts.push(pair(sentence!("The app itself"), &size(room.app)));
            parts.push(pair(sentence!("What it keeps"), &size(room.data)));
            parts.push(pair(
                sentence!("What it can fetch again"),
                &size(room.cache),
            ));
        }
        parts.push(Part::Switch {
            id: "frozen".into(),
            title: sentence!("This app is frozen").into(),
            on: self.frozen.contains(name),
        });
        parts.push(Part::Text(
            sentence!("A frozen app keeps everything it has, but does not run and is not shown on the phone.").into(),
        ));
        parts.push(Part::Buttons(vec![
            Button::new(sentence!("Stop"), tell("stop")),
            Button::new(sentence!("Copy the name"), Does::Copy(name.clone())),
        ]));
        parts.push(Part::Text(
            sentence!("With its data go its accounts, its settings and the files in it. Uninstalling takes them too.").into(),
        ));
        if app.system {
            parts.push(Part::Note {
                tone: Tone::Warn,
                text: sentence!("It came with the phone, which may not work well without it.")
                    .into(),
            });
        }
        parts.push(Part::Buttons(vec![
            Button::new(sentence!("Delete its data"), tell("clear")).danger(),
            Button::new(sentence!("Uninstall"), tell("uninstall")).danger(),
        ]));
        Screen {
            title: Some(name.as_str().into()),
            back: true,
            parts,
            ..Screen::default()
        }
    }
}
