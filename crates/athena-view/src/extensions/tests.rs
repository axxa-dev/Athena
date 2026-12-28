use super::*;
use athena_app::{
    extensions::page::{Process, Stop},
    program::Ran,
};
use athena_plugin_api::file::pack;
use std::{io, os::unix::net::UnixStream, time::Duration};

const ID: &str = "com.example.trial";
const MANIFEST: &str = r#"
extension = 1
id = "com.example.trial"
name = "Trial"
version = "1.0.0"
summary = "Tries what there is to try."
author = "Somebody"

[licence]
name = "Apache-2.0"
link = "https://www.apache.org/licenses/LICENSE-2.0"
explains = "Do as you like."
changes = "Nobody answers for it."

[notice]
explains = "It tries things."
changes = "Nothing."

[[page]]
id = "trial"
title = "Trial"
for = ["phone"]

[[right]]
id = "list"
name = "device.run"
commands = ["pm list {any}", "pm"]
why = "To be tried."

[[right]]
id = "remove"
name = "device.run"
commands = ["pm uninstall {word}"]
why = "To be tried too."
"#;

/// An extension whose page gives a file with `hello` in it.
fn file(version: &str) -> Vec<u8> {
    let shown = r#"{"parts":[{"row":{"title":"A file","does":{"save":{"name":"a.txt","file":{"at":0,"length":5}}}}}]}"#;
    let module = wat::parse_str(format!(
        r#"(module
            (import "athena" "show" (func $show (param i32 i32 i32 i32)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{}")
            (data (i32.const 1000) "hello")
            (func (export "athena_call") (param i32)
                (call $show (i32.const 0) (i32.const {}) (i32.const 1000) (i32.const 5))))"#,
        shown.replace('"', "\\\""),
        shown.len()
    ))
    .unwrap();
    pack(&module, &MANIFEST.replace("1.0.0", version), &[], None).unwrap()
}

/// A computer that knows a phone and another computer, and has no room on its disk.
#[derive(Default)]
struct Full {
    chosen: Mutex<Vec<u8>>,
    saved: Mutex<Vec<(String, Vec<u8>)>>,
}

impl Hands for Full {
    fn start(&self) -> io::Result<Process> {
        let (ours, theirs) = UnixStream::pair()?;
        std::thread::spawn(move || athena_plugin_runtime::serve(theirs.try_clone()?, theirs));
        let line = ours.try_clone()?;
        Ok(Process {
            from: Box::new(ours.try_clone()?),
            to: Box::new(ours),
            end: Box::new(move || drop(line.shutdown(std::net::Shutdown::Both))),
        })
    }

    fn run(&self, _: Option<&str>, _: Vec<String>, _: Stop) -> Result<Ran, Sentence> {
        Ok(Ran::default())
    }

    fn words(&self) -> Words {
        Words::ENGLISH
    }

    fn changed(&self) {}
}

impl Place for Full {
    const HERE: Kind = Kind::Computer;

    fn known(&self, key: &str) -> Option<(Kind, String)> {
        let kind = match key {
            "phone" => Kind::Phone,
            "computer" => Kind::Computer,
            _ => return None,
        };
        Some((kind, key.to_uppercase()))
    }

    fn choose(&self, then: Chosen) {
        then(Ok(self.chosen.lock().unwrap().clone()));
    }

    fn save(&self, name: &str, file: Vec<u8>, otherwise: Unsaved) {
        self.saved.lock().unwrap().push((name.to_owned(), file));
        otherwise(sentence!("There is no room."));
    }
}

struct Trial {
    shelf: Shelf<Full>,
    place: Arc<Full>,
    _home: tempfile::TempDir,
}

impl Trial {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let place = Arc::new(Full::default());
        Self {
            shelf: Shelf::new(Kept::open(home.path()), place.clone()),
            place,
            _home: home,
        }
    }

    fn choose(&self, file: Vec<u8>) {
        *self.place.chosen.lock().unwrap() = file;
        self.shelf.choose();
    }

    fn install(&self, version: &str) {
        self.choose(file(version));
        self.agree().unwrap();
        self.allow(Some(Grant::Always)).unwrap();
    }

    /// As the person does on the last page of what they read.
    fn agree(&self) -> Result<(), Sentence> {
        let Some(Offered::Extension { extension, .. }) = self.shelf.offered() else {
            panic!("nothing is offered")
        };
        self.shelf.install(&extension.digest)
    }

    /// On the phone.
    fn allow(&self, grant: Option<Grant>) -> Result<(), Sentence> {
        let phone = OpenedFor::Device("phone".into());
        self.shelf.allow(ID, "list", &phone, grant)
    }

    fn open(&self, on: OpenedFor) -> Result<(), Sentence> {
        self.shelf.open(ID, "trial", on)
    }

    fn open_for_the_phone(&self) {
        self.open(OpenedFor::Device("phone".into())).unwrap();
        assert!(self.shelf.opened().is_some());
    }

    /// The page once this is so of it.
    fn when(&self, so: impl Fn(&OpenedPage) -> bool) -> OpenedPage {
        for _ in 0..2000 {
            let page = self.shelf.opened().unwrap();
            if so(&page) {
                return page;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("it never was");
    }
}

#[test]
fn what_was_chosen_waits_for_a_yes() {
    let trial = Trial::new();
    let shelf = &trial.shelf;
    trial.choose(b"a letter".to_vec());
    assert!(matches!(shelf.offered(), Some(Offered::Refused(_))));
    trial.choose(file("1.0.0"));
    assert!(matches!(shelf.offered(), Some(Offered::Extension { .. })));
    assert!(shelf.list().extensions.is_empty());
    // One that could not be installed is still there to try again, and one that was declined is not.
    assert!(shelf.install("another").is_err());
    assert!(matches!(shelf.offered(), Some(Offered::Extension { .. })));
    shelf.decline();
    assert!(shelf.offered().is_none());
    assert!(shelf.install("").is_err());
    assert!(shelf.list().extensions.is_empty());

    trial.choose(file("1.0.0"));
    trial.agree().unwrap();
    assert!(shelf.offered().is_none());
    assert!(shelf.list().extensions[0].rights[0].given.is_empty());
    trial.allow(Some(Grant::Ask)).unwrap();
    let list = shelf.list();
    let right = &list.extensions[0].rights[0];
    let phone = OpenedFor::Device("phone".into());
    assert_eq!(right.given, [(phone.clone(), Grant::Ask)]);
    assert_eq!(right.kinds, [Kind::Phone]);
    assert_eq!(right.commands, ["pm list {any}", "pm"]);
    assert!(shelf.allow(ID, "list", &OpenedFor::Nothing, None).is_err());
    shelf.take_back(&Whose::Device(phone)).unwrap();
    assert!(shelf.list().extensions[0].rights[0].given.is_empty());
}

#[test]
fn a_page_opens_for_a_device_it_is_for_and_for_no_other() {
    let trial = Trial::new();
    trial.install("1.0.0");
    for other in [
        OpenedFor::Nothing,
        OpenedFor::Here,
        OpenedFor::Device("computer".into()),
        OpenedFor::Device("stranger".into()),
    ] {
        assert!(trial.open(other.clone()).is_err(), "{other:?}");
        assert!(trial.shelf.opened().is_none());
    }
    trial.open_for_the_phone();
    // Another page takes the place of the one that is open, also when it cannot be opened.
    assert!(trial.shelf.open(ID, "none", OpenedFor::Nothing).is_err());
    assert!(trial.shelf.opened().is_none());
}

#[test]
fn a_page_ends_when_what_it_was_opened_with_is_taken_back_replaced_or_removed() {
    let trial = Trial::new();
    trial.install("1.0.0");
    trial.open_for_the_phone();
    trial.allow(Some(Grant::Ask)).unwrap();
    let given = &trial.shelf.opened().unwrap().extension.rights[0].given;
    assert_eq!(given[0].1, Grant::Ask, "the page says how it is now");
    trial.allow(None).unwrap();
    assert!(trial.shelf.opened().is_none());

    trial.open_for_the_phone();
    trial.install("1.0.1");
    assert!(trial.shelf.opened().is_none());

    trial.open_for_the_phone();
    trial.shelf.remove(ID).unwrap();
    assert!(trial.shelf.opened().is_none());
    assert!(trial.shelf.list().extensions.is_empty());
}

#[test]
fn a_file_is_saved_as_the_page_gave_it_and_says_so_when_it_was_not() {
    let trial = Trial::new();
    trial.install("1.0.0");
    trial.open_for_the_phone();
    trial.when(|page| page.shown.is_some() && page.busy.is_none());
    trial.shelf.save("a.txt", Piece { at: 0, length: 5 });
    let hello = [("a.txt".to_owned(), b"hello".to_vec())];
    assert_eq!(*trial.place.saved.lock().unwrap(), hello);
    assert!(trial.shelf.opened().unwrap().trouble.is_some());
    // It is said until the person does something else.
    trial.shelf.tell(Call::Pressed("again".into()));
    assert!(trial.shelf.opened().unwrap().trouble.is_none());
    // What the page did not give is not saved.
    trial.when(|page| page.busy.is_none());
    trial.shelf.save("a.txt", Piece { at: 3, length: 9 });
    assert_eq!(*trial.place.saved.lock().unwrap(), hello);
}
