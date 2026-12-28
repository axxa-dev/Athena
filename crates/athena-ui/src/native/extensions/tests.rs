use super::{
    super::tests::{PhoneFixture, frame, press},
    *,
};
use crate::extensions::{ExtensionDeed, ExtensionList, ExtensionPage, ExtensionRight, Extensions};
use athena_plugin_api::{
    Screen,
    manifest::{Licence, Notice},
};
use std::sync::Mutex;

/// One extension with one page, which notes what is done about it and does nothing.
#[derive(Default)]
struct Trial {
    told: Mutex<Vec<String>>,
    offers: Mutex<bool>,
    /// The page that is open, and whether it is over.
    open: Mutex<Option<(Screen, bool)>>,
    given: Mutex<Option<Grant>>,
    asks: Mutex<Option<String>>,
}

impl Trial {
    fn note(&self, what: impl Into<String>) {
        self.told.lock().unwrap().push(what.into());
    }

    fn one(&self, given: Option<Grant>) -> Arc<Extension> {
        let given = given.map(|grant| (OpenedFor::Here, grant));
        let right = |id: &str, command: &str| ExtensionRight {
            id: id.into(),
            commands: vec![command.into()],
            why: "To try.".into(),
            kinds: vec![Kind::Phone],
            all: false,
            given: Vec::new(),
        };
        Arc::new(Extension {
            id: "com.example.trial".into(),
            name: "Trial".into(),
            version: "1.0.0".into(),
            summary: "Tries it.".into(),
            author: "Somebody".into(),
            licence: Licence {
                name: "MIT".into(),
                link: "https://example.com/mit".into(),
                explains: "Do as you like.".into(),
                changes: "Nobody answers for it.".into(),
            },
            notice: Notice {
                explains: "It tries things.".into(),
                changes: "Nothing yet.".into(),
            },
            digest: "d1".into(),
            source: None,
            picture: None,
            pages: vec![ExtensionPage {
                id: "page".into(),
                title: "Trials".into(),
                kinds: vec![Kind::Phone],
            }],
            rights: vec![
                ExtensionRight {
                    given: given.into_iter().collect(),
                    ..right("list", "pm list {word}")
                },
                right("remove", "pm uninstall {word}"),
                ExtensionRight {
                    kinds: vec![Kind::Computer],
                    ..right("other", "uname -a")
                },
            ],
        })
    }
}

impl Extensions for Arc<Trial> {
    fn list(&self) -> Arc<ExtensionList> {
        let extensions = vec![self.one(*self.given.lock().unwrap())];
        Arc::new(ExtensionList {
            extensions,
            broken: Vec::new(),
        })
    }
    fn choose(&self) {
        *self.offers.lock().unwrap() = true;
    }
    fn offered(&self) -> Option<Offered> {
        if !*self.offers.lock().unwrap() {
            return None;
        }
        Some(Offered::Extension {
            extension: self.one(None),
            instead_of: None,
        })
    }
    fn decline(&self) {
        *self.offers.lock().unwrap() = false;
    }
    fn install(&self, agreed: &str) -> Result<(), Sentence> {
        self.decline();
        self.note(format!("install {agreed}"));
        Ok(())
    }
    fn allow(
        &self,
        id: &str,
        right: &str,
        on: &OpenedFor,
        grant: Option<Grant>,
    ) -> Result<(), Sentence> {
        *self.given.lock().unwrap() = grant;
        self.note(format!("allow {id} {right} {on:?} {grant:?}"));
        Ok(())
    }
    fn take_back(&self, whose: &Whose) -> Result<(), Sentence> {
        *self.given.lock().unwrap() = None;
        self.note(format!("take back {whose:?}"));
        Ok(())
    }
    fn deeds(&self, most: usize) -> Vec<ExtensionDeed> {
        let deed = ExtensionDeed {
            when: t!("now"),
            name: "Trial".into(),
            on: None,
            command: "pm uninstall com.example".into(),
            end: (t!("You refused"), false),
        };
        vec![deed; most.min(1)]
    }
    fn remove(&self, id: &str) -> Result<(), Sentence> {
        self.note(format!("remove {id}"));
        Ok(())
    }
    fn open(&self, id: &str, page: &str, on: OpenedFor) -> Result<(), Sentence> {
        self.note(format!("open {id} {page} {on:?}"));
        let screen = Screen {
            parts: vec![
                Part::Heading("Allowed: everything".into()),
                Part::Field {
                    id: "find".into(),
                    title: "Find".into(),
                    text: String::new(),
                },
                Part::Row {
                    title: "First".into(),
                    detail: None,
                    does: Some(Does::Tell("first".into())),
                },
            ],
            ..Screen::default()
        };
        *self.open.lock().unwrap() = Some((screen, false));
        Ok(())
    }
    fn opened(&self) -> Option<OpenedPage> {
        let (screen, over) = self.open.lock().unwrap().clone()?;
        Some(OpenedPage {
            extension: self.one(*self.given.lock().unwrap()),
            page: "page".into(),
            title: "Trials".into(),
            on: OpenedFor::Here,
            question: self.asks.lock().unwrap().clone(),
            shown: Some(Arc::new(Shown::new(screen).unwrap())),
            busy: None,
            ended: over.then(|| t!("It ended by itself.")),
            trouble: None,
        })
    }
    fn tell(&self, call: Call) {
        self.note(format!("{call:?}"));
    }
    fn answer(&self, yes: bool) {
        *self.asks.lock().unwrap() = None;
        self.note(format!("answer {yes}"));
    }
    fn save(&self, name: &str, _: Piece) {
        self.note(format!("save {name}"));
    }
    fn close(&self) {
        *self.open.lock().unwrap() = None;
        self.note("close");
    }
}

fn window() -> (App, Arc<Trial>) {
    let trial = Arc::new(Trial::default());
    let phone = PhoneFixture::with(trial.clone());
    (App::new(Arc::new(phone), None).unwrap(), trial)
}

fn opened(app: &mut App) {
    app.go(Page::Extension);
    app.extended.shown = Some("com.example.trial".into());
    let open = Extend::Open("com.example.trial".into(), "page".into(), OpenedFor::Here);
    frame(app, 1600.);
    press(app, Action::Extend(open));
    app.entered = None;
}

/// What was done since this was asked last.
fn done(trial: &Trial) -> Vec<String> {
    std::mem::take(&mut trial.told.lock().unwrap())
}

fn allow(right: &str, grant: Option<Grant>) -> Action {
    let id = "com.example.trial".to_owned();
    Action::Extend(Extend::Allow(id, right.into(), OpenedFor::Here, grant))
}

fn can(app: &App, action: &Action) -> bool {
    app.actions.current.iter().any(|(_, one)| one == action)
}

#[test]
fn what_athena_says_of_an_extension_stands_above_whatever_that_says() {
    let (mut app, trial) = window();
    opened(&mut app);
    assert_eq!(done(&trial), ["open com.example.trial page Here"]);
    // With nothing allowed all of it is there, but what is of use on another kind of device.
    let text = frame(&mut app, 1600.).text;
    let athena = text.find("pm list ‹a name›").unwrap();
    assert!(athena < text.find("Allowed: everything").unwrap());
    assert!(text.contains("pm uninstall ‹a name›") && !text.contains("uname"));
    // Once something is given the page is opened anew, and the rest is a line that leads to it.
    press(&mut app, allow("list", Some(Grant::Ask)));
    assert_eq!(
        done(&trial),
        [
            "allow com.example.trial list Here Some(Ask)",
            "open com.example.trial page Here"
        ]
    );
    let text = frame(&mut app, 1600.).text;
    assert!(text.contains("1 of 2 allowed") && !text.contains("pm uninstall"));
}

#[test]
fn what_it_is_about_to_do_is_asked_in_place_of_whatever_it_shows() {
    let (mut app, trial) = window();
    opened(&mut app);
    done(&trial);
    trial.open.lock().unwrap().as_mut().unwrap().0.title = Some("Press Run it".into());
    *trial.asks.lock().unwrap() = Some("pm uninstall com.example".into());
    let text = frame(&mut app, 1600.).text;
    assert!(text.contains("pm uninstall com.example") && text.contains("Trial is about to run"));
    for said in ["Allowed: everything", "First", "Press Run it"] {
        assert!(!text.contains(said), "{said}");
    }
    let yes = Action::Extend(Extend::Answer(true));
    assert!(can(&app, &Action::Extend(Extend::Answer(false))));
    press(&mut app, yes.clone());
    assert_eq!(done(&trial), ["answer true"]);
    let text = frame(&mut app, 1600.).text;
    assert!(text.contains("Allowed: everything") && !can(&app, &yes));
}

#[test]
fn it_is_installed_from_the_last_page_of_what_is_read_and_from_no_other() {
    let (mut app, trial) = window();
    let install = Action::Extend(Extend::Install("d1".into()));
    let next = |page| Action::Extend(Extend::Read(page));
    let offer = |app: &mut App| {
        app.go(Page::Extensions);
        trial.choose();
        app.look_at_offer();
    };
    offer(&mut app);
    for (page, words) in [
        (0, "Before you install it"),
        (1, "Do as you like."),
        (2, "It tries things."),
    ] {
        let text = frame(&mut app, 1600.).text;
        assert!(
            app.page == Page::Extension && text.contains(words),
            "{page}"
        );
        assert_eq!(can(&app, &install), page == 2);
        // Nothing can be allowed before it is there.
        assert!(!can(&app, &allow("list", Some(Grant::Always))));
        if page < 2 {
            press(&mut app, next(page + 1));
        }
    }
    press(&mut app, install.clone());
    assert_eq!(done(&trial), ["install d1"]);
    // The next one is read from its beginning. Back is a page back, and from the first one away.
    offer(&mut app);
    frame(&mut app, 1600.);
    press(&mut app, next(1));
    app.back();
    assert!(app.page == Page::Extension && trial.offered().is_some());
    let text = frame(&mut app, 1600.).text;
    assert!(text.contains("Before you install it") && !can(&app, &install));
    app.back();
    assert!(app.page == Page::Extensions && trial.offered().is_none());
}

#[test]
fn all_that_is_allowed_stands_on_one_page_and_is_taken_back_there() {
    let (mut app, trial) = window();
    app.go(Page::Permissions);
    let text = frame(&mut app, 1600.).text;
    let take = |whose| {
        let take = Action::Extend(Extend::TakeBack(whose));
        move |action: &Action| matches!(action, Action::Confirm(_, does) if **does == take)
    };
    let this = take(Whose::Extension("com.example.trial".into()));
    let there = |app: &App, is: &dyn Fn(&Action) -> bool| {
        app.actions.current.iter().any(|(_, action)| is(action))
    };
    assert!(text.contains("Nothing allowed") && !there(&app, &this));
    let unfold = Some(("com.example.trial".to_owned(), OpenedFor::Here));
    press(&mut app, Action::Extend(Extend::Unfold(unfold)));
    let text = frame(&mut app, 1600.).text;
    assert!(text.contains("pm uninstall ‹a name›") && text.contains("Trial says: To try."));
    press(&mut app, allow("list", Some(Grant::Always)));
    assert_eq!(
        done(&trial),
        ["allow com.example.trial list Here Some(Always)"]
    );
    assert!(frame(&mut app, 1600.).text.contains("1 of 2 allowed") && there(&app, &this));
    // The same by the device.
    press(&mut app, Action::Extend(Extend::By(By::Device)));
    assert!(frame(&mut app, 1600.).text.contains("1 of 2 allowed"));
    assert!(there(&app, &take(Whose::Device(OpenedFor::Here))));
    press(&mut app, Action::Extend(Extend::By(By::Deed)));
    let text = frame(&mut app, 1600.).text;
    assert!(text.contains("pm uninstall com.example") && text.contains("You refused"));
}

#[test]
fn back_is_the_extensions_where_it_has_one_and_else_leaves_and_ends_it() {
    let (mut app, trial) = window();
    opened(&mut app);
    trial.open.lock().unwrap().as_mut().unwrap().0.back = true;
    done(&trial);
    app.back();
    assert_eq!(
        (done(&trial), app.page),
        (vec!["Back".to_owned()], Page::Opened)
    );
    trial.open.lock().unwrap().as_mut().unwrap().0.back = false;
    app.back();
    assert_eq!(
        (done(&trial), app.page),
        (vec!["close".to_owned()], Page::Extension)
    );
    // Any other way out ends it too.
    opened(&mut app);
    done(&trial);
    app.go(Page::Connect);
    assert_eq!(done(&trial), ["close"]);
}

#[test]
fn what_is_written_is_told_letter_by_letter_and_stays() {
    let (mut app, trial) = window();
    opened(&mut app);
    done(&trial);
    frame(&mut app, 1600.);
    press(
        &mut app,
        Action::Edit(Field::Extension("find".into()), String::new()),
    );
    let (target, editor) = app.editor().unwrap();
    editor.insert("map");
    assert!(app.event(target, UiEvent::Input(Input::Type)));
    assert_eq!(done(&trial), [r#"Written { id: "find", text: "map" }"#]);
    assert!(app.event(target, UiEvent::Input(Input::Submit)));
    assert!(app.editor().is_none());
    assert!(frame(&mut app, 1600.).text.contains("map"));
}

#[test]
fn nothing_can_be_pressed_on_a_page_that_is_over_but_opening_it_again() {
    let (mut app, trial) = window();
    opened(&mut app);
    let first = Action::Extend(Extend::Tell(Call::Pressed("first".into())));
    frame(&mut app, 1600.);
    press(&mut app, first.clone());
    done(&trial);
    trial.open.lock().unwrap().as_mut().unwrap().1 = true;
    let text = frame(&mut app, 1600.).text;
    assert!(text.contains("It ended by itself.") && text.contains("First"));
    assert!(
        !app.actions
            .current
            .iter()
            .any(|(_, action)| *action == first)
    );
    press(&mut app, Action::Extend(Extend::Again));
    assert_eq!(done(&trial), ["open com.example.trial page Here"]);
}
