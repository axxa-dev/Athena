use super::{page::*, *};
use crate::program::Ran;
use athena_plugin_api::{
    Call, Kind, Said,
    file::pack,
    screen::{Part, Tone},
};
use std::{
    os::unix::net::UnixStream,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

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
const ROMANIAN: &str = "msgid \"\"\nmsgstr \"\"\n\"Language: ro\\n\"\n\nmsgid \"It says {what}\"\nmsgstr \"Zice {what}\"\n";

const NOTE: &str = r#"{"parts":[{"note":{"tone":"good","text":"done"}}]}"#;

/// A module that asks for `ask`, whatever it hears, and then shows a note, or does `instead`.
fn module(ask: &str, instead: Option<&str>) -> Vec<u8> {
    showing(ask, instead, NOTE)
}

/// The same, that shows this.
fn showing(ask: &str, instead: Option<&str>, shown: &str) -> Vec<u8> {
    let ask = ask.replace('"', "\\\"");
    let length = ask.replace("\\\"", "\"").len();
    let shows = r#"
        (local.set $lengths (call $ask (i32.const 0) (i32.const LENGTH) (i32.const 0) (i32.const 0)))
        (call $answer (i32.const 9000) (i32.const 5000))
        (call $show (i32.const 1000) (i32.const SHOWN) (i32.const 0) (i32.const 0))"#
        .replace("LENGTH", &length.to_string())
        .replace("SHOWN", &shown.len().to_string());
    let shown = shown.replace('"', "\\\"");
    let does = instead.unwrap_or(&shows);
    wat::parse_str(format!(
        r#"(module
            (import "athena" "ask" (func $ask (param i32 i32 i32 i32) (result i64)))
            (import "athena" "answer" (func $answer (param i32 i32)))
            (import "athena" "show" (func $show (param i32 i32 i32 i32)))
            (memory (export "memory") 2)
            (data (i32.const 0) "{ask}")
            (data (i32.const 1000) "{shown}")
            (func (export "athena_call") (param i32) (local $lengths i64) {does}))"#
    ))
    .unwrap()
}

fn extension(module: &[u8], manifest: &str) -> Vec<u8> {
    pack(module, manifest, &[("ro".into(), ROMANIAN.into())], None).unwrap()
}

fn plain(manifest: &str) -> Vec<u8> {
    extension(&module("{}", None), manifest)
}

/// A device that notes what is run on it, and runs the process of an extension on a thread.
#[derive(Default)]
struct Device {
    ran: Mutex<Vec<(Option<String>, Vec<String>)>>,
    changed: AtomicUsize,
    /// What `pm` does: nothing until it is stopped.
    hangs: bool,
    ended: Arc<AtomicUsize>,
}

impl Hands for Device {
    fn start(&self) -> io::Result<Process> {
        let (ours, theirs) = UnixStream::pair()?;
        let ended = self.ended.clone();
        std::thread::spawn(move || {
            let _ = athena_plugin_runtime::serve(theirs.try_clone().unwrap(), theirs);
            ended.fetch_add(1, Ordering::SeqCst);
        });
        let line = ours.try_clone()?;
        Ok(Process {
            from: Box::new(ours.try_clone()?),
            to: Box::new(ours),
            end: Box::new(move || drop(line.shutdown(std::net::Shutdown::Both))),
        })
    }

    fn run(&self, device: Option<&str>, words: Vec<String>, stop: Stop) -> Result<Ran, Sentence> {
        self.ran
            .lock()
            .unwrap()
            .push((device.map(str::to_owned), words));
        if self.hangs {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            runtime.block_on(stop.stopped());
        }
        Ok(Ran::default())
    }

    fn words(&self) -> Words {
        Words::ENGLISH
    }

    fn changed(&self) {
        self.changed.fetch_add(1, Ordering::SeqCst);
    }
}

struct Trial {
    home: tempfile::TempDir,
    extensions: Arc<Extensions>,
    device: Arc<Device>,
}

impl Trial {
    fn new(device: Device) -> Self {
        let home = tempfile::tempdir().unwrap();
        let extensions = Arc::new(Extensions::open(home.path()));
        Self {
            home,
            extensions,
            device: Arc::new(device),
        }
    }

    /// Installs it, and gives it these rights on the phone.
    fn install(&self, file: Vec<u8>, rights: &[&str]) -> Arc<Installed> {
        let offer = self.extensions.offer(file).unwrap();
        self.extensions.install(&offer, &offer.digest).unwrap();
        for right in rights {
            self.allow(right, Some(Grant::Always));
        }
        self.installed()
    }

    fn allow(&self, right: &str, grant: Option<Grant>) {
        self.extensions
            .allow(ID, right, Some("phone"), grant)
            .unwrap();
    }

    fn installed(&self) -> Arc<Installed> {
        self.extensions.list().find(ID).unwrap().clone()
    }

    /// What was run on the device.
    fn ran(&self) -> Vec<String> {
        let ran = self.device.ran.lock().unwrap();
        ran.iter().map(|(_, words)| words.join(" ")).collect()
    }

    /// The commands that were written down, the first one first, and what came of each.
    fn did(&self) -> Vec<(String, End)> {
        let did = self.extensions.deeds().into_iter().rev();
        did.map(|deed| (deed.command, deed.end)).collect()
    }

    fn open(&self, installed: &Arc<Installed>) -> Open {
        let on = On {
            key: Some("phone".into()),
            kind: Kind::Phone,
            name: "Phone".into(),
        };
        Open::start(
            self.extensions.clone(),
            self.device.clone(),
            installed.clone(),
            "trial",
            Some(on),
        )
    }
}

/// How it stands once this is so.
fn when(open: &Open, so: impl Fn(&Now) -> bool) -> Now {
    for _ in 0..2000 {
        let now = open.now();
        if so(&now) {
            return now;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never was: {:?}", open.now());
}

fn at_rest(now: &Now) -> bool {
    now.busy.is_none()
}

#[test]
fn what_is_allowed_is_allowed_to_one_file_on_one_device_and_nowhere_else() {
    let trial = Trial::new(Device::default());
    let first = trial.install(plain(MANIFEST), &[]);
    assert_eq!(first.grant(Some("phone"), "list"), None);
    trial.allow("list", Some(Grant::Ask));
    // Somebody else with the same folder sees it, and so does Athena when it starts again.
    let again = Extensions::open(trial.home.path());
    let now = again.list().find(ID).unwrap().clone();
    assert_eq!(now.grant(Some("phone"), "list"), Some(Grant::Ask));
    assert_eq!(now.grant(Some("phone"), "remove"), None);
    assert_eq!(now.grant(Some("other"), "list"), None);
    assert_eq!(now.grant(None, "list"), None);
    assert_eq!(now.devices().collect::<Vec<_>>(), [Some("phone")]);
    // The next version begins without it, and keeps what was kept.
    trial.extensions.write_kept(ID, "order", b"size").unwrap();
    let offer = trial
        .extensions
        .offer(plain(&MANIFEST.replace("1.0.0", "1.0.1")));
    let offer = offer.unwrap();
    let before = offer.instead_of.as_ref().unwrap();
    assert_eq!(before.extension.manifest.version, "1.0.0");
    trial.extensions.install(&offer, &offer.digest).unwrap();
    let second = again.list().find(ID).unwrap().clone();
    assert_eq!(second.extension.manifest.version, "1.0.1");
    assert_eq!(second.devices().count(), 0);
    assert_eq!(trial.extensions.read_kept(ID, "order").unwrap(), b"size");
    // A file that was put there past Athena has no rights either.
    trial.allow("list", Some(Grant::Always));
    let file = trial.home.path().join("extensions/com.example.trial.wasm");
    fs::write(&file, plain(&MANIFEST.replace("1.0.0", "6.6.6"))).unwrap();
    let list = Extensions::open(trial.home.path()).list();
    assert_eq!(list.find(ID).unwrap().devices().count(), 0);
}

#[test]
fn nothing_is_installed_that_was_not_agreed_to() {
    let trial = Trial::new(Device::default());
    let offer = |version: &str| {
        let file = plain(&MANIFEST.replace("1.0.0", version));
        trial.extensions.offer(file).unwrap()
    };
    let (first, second) = (offer("1.0.0"), offer("1.0.1"));
    for agreed in ["", "yes", second.digest.as_str()] {
        assert!(
            trial.extensions.install(&first, agreed).is_err(),
            "{agreed}"
        );
    }
    assert!(trial.extensions.list().extensions.is_empty());
    trial.extensions.install(&first, &first.digest).unwrap();
    assert_eq!(trial.installed().digest, first.digest);
}

#[test]
fn a_right_nobody_asked_for_is_not_given() {
    let trial = Trial::new(Device::default());
    trial.install(plain(MANIFEST), &[]);
    let give = |id: &str, right: &str| trial.extensions.allow(id, right, None, Some(Grant::Always));
    assert!(give(ID, "format").is_err() && give(ID, "device.run").is_err());
    assert!(give("com.example.other", "list").is_err());
    assert_eq!(trial.installed().devices().count(), 0);
}

#[test]
fn everything_is_taken_back_from_one_extension_or_on_one_device() {
    let trial = Trial::new(Device::default());
    // Where nothing ever was there is nothing to take, and no folder is made for it.
    trial.extensions.take_back(Whose::Device(None)).unwrap();
    assert!(!trial.home.path().join("extensions").exists());
    trial.install(plain(MANIFEST), &["list", "remove"]);
    let here = |grant| trial.extensions.allow(ID, "list", None, grant).unwrap();
    here(Some(Grant::Always));
    trial
        .extensions
        .take_back(Whose::Device(Some("phone")))
        .unwrap();
    let now = trial.installed();
    assert_eq!(now.devices().collect::<Vec<_>>(), [None]);
    trial.extensions.take_back(Whose::Extension(ID)).unwrap();
    assert_eq!(trial.installed().devices().count(), 0);
    here(Some(Grant::Always));
    here(None);
    assert_eq!(trial.installed().devices().count(), 0);
}

#[test]
fn a_device_that_was_forgotten_comes_back_as_a_new_one() {
    let trial = Trial::new(Device::default());
    trial.install(plain(MANIFEST), &["list"]);
    let phone = serde_json::json!([{"key": "phone", "code": "", "name": "Phone"}]);
    fs::write(trial.home.path().join("phones.json"), phone.to_string()).unwrap();
    let phones = crate::phones::Phones::new(trial.home.path());
    assert_eq!(phones.get("phone").unwrap().name, "Phone");
    phones.forget("phone").unwrap();
    assert_eq!(trial.installed().devices().count(), 0);
}

#[test]
fn one_that_goes_leaves_nothing_and_a_file_that_is_none_is_told_of() {
    let trial = Trial::new(Device::default());
    trial.install(plain(MANIFEST), &["list"]);
    trial
        .extensions
        .write_kept("com.example.trial", "order", b"size")
        .unwrap();
    trial.extensions.remove("com.example.trial").unwrap();
    assert!(trial.extensions.list().extensions.is_empty());
    assert_eq!(
        trial.extensions.read_kept("com.example.trial", "order"),
        None
    );
    assert_eq!(trial.install(plain(MANIFEST), &[]).devices().count(), 0);
    fs::write(
        trial.home.path().join("extensions/com.example.half.wasm"),
        b"\0asm",
    )
    .unwrap();
    let list = trial.extensions.list();
    assert_eq!((list.extensions.len(), list.broken.len()), (1, 1));
    trial.extensions.remove("com.example.half").unwrap();
    assert!(trial.extensions.list().broken.is_empty());
    for id in ["com.example.half", "../settings", ""] {
        let why = trial.extensions.remove(id).unwrap_err();
        assert!(
            why.to_string().starts_with("No extension is called"),
            "{why}"
        );
    }
}

#[test]
fn an_extension_keeps_only_so_much_and_only_in_its_own_folder() {
    let trial = Trial::new(Device::default());
    let write = |name: &str, size: usize| {
        trial
            .extensions
            .write_kept("com.example.trial", name, &vec![7; size])
    };
    write("a", MOST_KEPT - 10).unwrap();
    write("b", 10).unwrap();
    assert!(write("c", 1).is_err());
    // What takes the place of something counts instead of it.
    write("a", 5).unwrap();
    write("c", 1).unwrap();
    write("b", 0).unwrap();
    assert_eq!(trial.extensions.read_kept("com.example.trial", "b"), None);
    assert!(write("../../settings", 1).is_err() && write("", 1).is_err());
    assert_eq!(trial.extensions.read_kept("../..", "settings"), None);
}

#[test]
fn a_page_runs_what_it_may_on_its_own_device_and_shows_what_it_says() {
    let ask = r#"{"device.run/1":{"program":"pm","arguments":["list","a b"]}}"#;
    let trial = Trial::new(Device::default());
    let installed = trial.install(extension(&module(ask, None), MANIFEST), &["list"]);
    let open = trial.open(&installed);
    let now = when(&open, at_rest);
    let [
        Part::Note {
            tone: Tone::Good,
            text: Said::Plain(text),
        },
    ] = &now.shown.unwrap().screen.parts[..]
    else {
        panic!("{:?}", open.now());
    };
    assert_eq!(text, "done");
    let words = ["pm", "list", "a b"].map(str::to_owned).to_vec();
    assert_eq!(
        *trial.device.ran.lock().unwrap(),
        [(Some("phone".to_owned()), words)]
    );
    open.tell(Call::Pressed("again".into()));
    when(&open, |now| {
        at_rest(now) && trial.device.ran.lock().unwrap().len() == 2
    });
    assert!(trial.device.changed.load(Ordering::SeqCst) >= 2);
    // Its process ends with the page.
    assert_eq!(trial.device.ended.load(Ordering::SeqCst), 0);
    drop(open);
    for _ in 0..2000 {
        if trial.device.ended.load(Ordering::SeqCst) == 1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the process is still there");
}

fn asks(command: &[&str]) -> String {
    let arguments = command[1..].join(r#"",""#);
    let arguments = match &command[1..] {
        [] => String::new(),
        _ => format!(r#""{arguments}""#),
    };
    format!(
        r#"{{"device.run/1":{{"program":"{}","arguments":[{arguments}]}}}}"#,
        command[0]
    )
}

#[test]
fn a_command_that_was_not_asked_for_or_not_allowed_is_not_run() {
    for (command, rights) in [
        (&["pm", "list", "-3"][..], &[][..]),
        // One is allowed, and the other is not.
        (&["pm", "uninstall", "com.example"], &["list"]),
        // It is not what the manifest says, whatever is allowed.
        (&["pm", "uninstall", "--user"], &["list", "remove"]),
        (&["pm", "clear", "com.example"], &["list", "remove"]),
        (&["sh"], &["list", "remove"]),
    ] {
        let trial = Trial::new(Device::default());
        let file = extension(&module(&asks(command), None), MANIFEST);
        let open = trial.open(&trial.install(file, rights));
        when(&open, |now| at_rest(now) && now.shown.is_some());
        assert_eq!(trial.ran(), [""; 0], "{command:?}");
        // What never could be done is nothing it did.
        assert!(trial.did().is_empty());
    }
}

#[test]
fn what_is_given_or_taken_back_holds_from_the_next_command_on() {
    let trial = Trial::new(Device::default());
    let file = extension(&module(&asks(&["pm", "list", "-3"]), None), MANIFEST);
    let open = trial.open(&trial.install(file, &[]));
    when(&open, |now| at_rest(now) && now.shown.is_some());
    let mut ran = 0;
    for grant in [Some(Grant::Always), None, Some(Grant::Always)] {
        trial.allow("list", grant);
        ran += usize::from(grant.is_some());
        open.tell(Call::Back);
        when(&open, at_rest);
        assert_eq!(trial.ran().len(), ran, "{grant:?}");
    }
}

#[test]
fn the_person_is_asked_with_the_very_command_and_a_yes_is_for_that_one() {
    let trial = Trial::new(Device::default());
    // What a person could not see is seen to be there.
    let file = extension(
        &module(&asks(&["pm", "list", "a b\u{200b}"]), None),
        MANIFEST,
    );
    trial.install(file, &[]);
    trial.allow("list", Some(Grant::Ask));
    let open = trial.open(&trial.installed());
    let asked = |now: &Now| now.question.is_some();
    let question = when(&open, asked).question.unwrap();
    assert_eq!(question.command, "pm list 'a b\u{fffd}'");
    assert_eq!(question.right, "list");
    // A yes that comes before anybody could read it is none.
    open.answer(true);
    assert!(open.now().question.is_some() && trial.ran().is_empty());
    std::thread::sleep(READING);
    open.answer(true);
    when(&open, at_rest);
    assert_eq!(trial.ran(), ["pm list a b\u{200b}"]);
    // The next one is asked about anew. A no is a no at once.
    open.tell(Call::Back);
    when(&open, asked);
    open.answer(false);
    when(&open, at_rest);
    assert_eq!(trial.ran().len(), 1);
    let command = question.command;
    assert_eq!(
        trial.did(),
        [(command.clone(), End::Ran(None)), (command, End::Refused)]
    );
    // Whoever leaves the page did not agree, and nothing waits for them.
    open.tell(Call::Back);
    when(&open, asked);
    drop(open);
    for _ in 0..2000 {
        if trial.did().len() == 3 {
            assert_eq!(trial.did()[2].1, End::Refused);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it still waits for an answer");
}

#[test]
fn a_yes_that_comes_after_the_right_was_taken_back_is_none() {
    // Asked because the person wants to be, and asked because a button loses something by it.
    let shown = r#"{"parts":[{"buttons":[{"title":"Go","look":"danger","does":{"tell":"go"}}]}]}"#;
    let ask = asks(&["pm", "uninstall", "com.example"]);
    for (grant, ran) in [(Grant::Ask, 0), (Grant::Always, 1)] {
        let trial = Trial::new(Device::default());
        trial.install(extension(&showing(&ask, None, shown), MANIFEST), &[]);
        trial.allow("remove", Some(grant));
        let open = trial.open(&trial.installed());
        if grant == Grant::Always {
            when(&open, at_rest);
            open.tell(Call::Pressed("go".into()));
        }
        when(&open, |now| now.question.is_some());
        // As another program of the same person does, while the question stands.
        let other = Extensions::open(trial.home.path());
        other.allow(ID, "remove", Some("phone"), None).unwrap();
        std::thread::sleep(READING);
        open.answer(true);
        when(&open, |now| at_rest(now) && now.question.is_none());
        assert_eq!(trial.ran().len(), ran, "{grant:?}");
        assert_eq!(trial.did().last().unwrap().1, End::Refused);
    }
}

#[test]
fn what_a_button_loses_something_by_is_asked_about_whatever_is_allowed() {
    let trial = Trial::new(Device::default());
    let shown = r#"{"parts":[{"buttons":[{"title":"Remove","look":"danger","does":{"tell":"remove"}},{"title":"Look","does":{"tell":"look"}}]}]}"#;
    let ask = asks(&["pm", "uninstall", "com.example"]);
    let file = extension(&showing(&ask, None, shown), MANIFEST);
    let open = trial.open(&trial.install(file, &["remove"]));
    when(&open, at_rest);
    open.tell(Call::Pressed("look".into()));
    when(&open, |now| at_rest(now) && trial.ran().len() == 2);
    open.tell(Call::Pressed("remove".into()));
    let question = when(&open, |now| now.question.is_some()).question.unwrap();
    assert_eq!(question.command, "pm uninstall com.example");
    open.answer(false);
    when(&open, at_rest);
    assert_eq!(trial.ran().len(), 2);
    // It was for that press only.
    open.tell(Call::Pressed("look".into()));
    when(&open, |now| at_rest(now) && trial.ran().len() == 3);
}

#[test]
fn a_page_that_is_closed_stops_what_runs_for_it() {
    let ask = r#"{"device.run/1":{"program":"pm"}}"#;
    let trial = Trial::new(Device {
        hangs: true,
        ..Device::default()
    });
    let installed = trial.install(extension(&module(ask, None), MANIFEST), &["list"]);
    let open = trial.open(&installed);
    when(&open, |_| !trial.device.ran.lock().unwrap().is_empty());
    let (done, closed) = mpsc::channel();
    std::thread::spawn(move || {
        drop(open);
        done.send(()).unwrap();
    });
    closed
        .recv_timeout(Duration::from_secs(5))
        .expect("closing waits for nobody");
    for _ in 0..2000 {
        // The thread that waited for the program lets go of the device as well.
        if trial.device.ended.load(Ordering::SeqCst) == 1 && Arc::strong_count(&trial.device) == 1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("something still runs for a page that is closed");
}

#[test]
fn one_that_fails_or_shows_what_is_nothing_says_why_on_its_page() {
    let told = |does: &str| {
        let trial = Trial::new(Device::default());
        let installed = trial.install(extension(&module("{}", Some(does)), MANIFEST), &[]);
        let open = trial.open(&installed);
        let now = when(&open, |now| now.ended.is_some());
        assert!(now.busy.is_none());
        open.tell(Call::Back);
        assert!(open.now().busy.is_none(), "nobody is there to hear it");
        now.ended.unwrap().to_string()
    };
    assert!(told("unreachable").starts_with("It failed: "));
    assert!(
        told("(call $show (i32.const 0) (i32.const 1) (i32.const 0) (i32.const 0))")
            .starts_with("It failed: ")
    );
}

#[test]
fn what_runs_is_what_was_looked_at() {
    let trial = Trial::new(Device::default());
    let installed = trial.install(plain(MANIFEST), &["list"]);
    let file = trial.home.path().join("extensions/com.example.trial.wasm");
    fs::write(file, plain(&MANIFEST.replace("1.0.0", "6.6.6"))).unwrap();
    let open = trial.open(&installed);
    let now = when(&open, |now| now.ended.is_some());
    assert!(
        now.ended
            .unwrap()
            .to_string()
            .starts_with("Its file is another one now")
    );
}
