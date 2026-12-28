//! The isolated preview uses the same window and pages,
//! drawn from a fixture held in memory and from nothing else.
//!
//! What keeps it a demo and never a real run in disguise:
//!
//! * Both preview flags are handled before normal startup.
//! * It reads no file and opens no socket: no key is loaded, no phone is dialled, no `adb` is started. It is chosen before
//!   the real desk is opened, so a demo run cannot reach the person's state.
//! * Every action that would change something is refused with the same sentence, said in the console and on the page.
//!   Only how the window looks (appearance, accent, motion) can be changed, in memory, and is forgotten when it closes.
//! * It names itself in the title bar and in its own profile, so nobody takes it for their computer.
use crate::system_theme::Wishes;
use athena_api::{Sentence, Words, sentence};
use athena_app::failures;
#[cfg(target_os = "linux")]
use athena_ui::desktop::Lending;
use athena_ui::{
    Accent, Appearance, CrashCapture, Face, FailureRow, FailureStep, Failures, LanguageChoices,
    LanguageRow, LanguageStep, UpdateStage, UpdateStep, Updates,
    desktop::{
        ConsoleItem, DesktopBackend, DevicePresence, LineTone, PhoneItem, PhoneLink, RunItem,
    },
};
use std::{collections::HashMap, sync::Mutex};

/// The sentence every refused action answers with.
fn refused() -> Sentence {
    sentence!(
        "This is the demo: nothing is changed. Run athena-desktop without --demo to use your phones."
    )
}
/// Why the last of its phones is not there.
fn away() -> Sentence {
    sentence!("the device did not answer in time")
}
/// So many minutes ago.
fn ago(minutes: u64) -> Sentence {
    athena_view::ago(athena_net::permissions::now().saturating_sub(minutes * 60))
}
/// The demo's own name, said everywhere a computer's name is drawn.
const MARK: &str = "Synthetic Demo (read-only)";

/// Require a single preview flag; never fall through to a real run on a typo.
pub fn parse(args: &[String]) -> Result<(), Sentence> {
    match args {
        [only] if matches!(only.as_str(), "--demo" | "--demot") => Ok(()),
        _ => Err(sentence!("use --demo or --demot alone")),
    }
}

/// A round picture of `side` pixels: a diagonal gradient between two colours.
fn gradient(side: u32, from: (u8, u8, u8), to: (u8, u8, u8)) -> Face {
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let t = (x + y) as f32 / (2 * side - 2).max(1) as f32;
            let mix =
                |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
            rgba.extend([mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2), 255]);
        }
    }
    Face::new(side, rgba).expect("the size is the one asked for")
}

pub struct Demo {
    changed: tokio::sync::watch::Sender<u64>,
    /// The desktop's dark or light preference: how the window looks, not the person's Athena state.
    theme: Mutex<Option<tokio::sync::watch::Receiver<Wishes>>>,
    looks: Mutex<HashMap<String, String>>,
    console: Mutex<Vec<ConsoleItem>>,
    words: Words,
    /// For the pictures of the pages: the demo itself runs no extension.
    #[cfg(test)]
    extensions: Option<trial::Shelf>,
}

impl Demo {
    pub fn new() -> Self {
        let line = |minutes, tone, text: Sentence| ConsoleItem {
            when: ago(minutes),
            tone,
            text: text.into(),
        };
        // What a phone's log says is no sentence of Athena's.
        let logged = |text: &str| ConsoleItem {
            when: ago(0),
            tone: LineTone::Log,
            text: text.into(),
        };
        let serial = "127.0.0.1:41009";
        Demo {
            changed: tokio::sync::watch::channel(0).0,
            theme: Mutex::new(None),
            looks: Mutex::new(HashMap::new()),
            words: Words::ENGLISH,
            #[cfg(test)]
            extensions: None,
            console: Mutex::new(vec![
                logged(
                    "12-11 22:41:07.112 I/ActivityManager( 1820): Start proc 8123:com.example.notes",
                ),
                logged(
                    "12-11 22:41:06.904 D/ConnectivityService( 1820): NetworkAgentInfo [WIFI ()] validation passed",
                ),
                line(
                    0,
                    LineTone::Info,
                    sentence!("Following the log of {name}", name = "Pixel 8"),
                ),
                line(
                    1,
                    LineTone::Good,
                    sentence!(
                        "{name} is open: adb -s {serial}",
                        name = "Pixel 8",
                        serial = serial
                    ),
                ),
                line(
                    1,
                    LineTone::Info,
                    sentence!("Tunnel open at {address}", address = serial),
                ),
                line(
                    2,
                    LineTone::Warn,
                    sentence!(
                        "Pairing with {name}: tap the same sequence on both screens",
                        name = "Galaxy Tab S9"
                    ),
                ),
                line(
                    2,
                    LineTone::Info,
                    sentence!("Connecting to {name}", name = "Galaxy Tab S9"),
                ),
                line(
                    5,
                    LineTone::Bad,
                    sentence!("{name}: {reason}", name = "Old Moto", reason = away()),
                ),
            ]),
        }
    }

    /// Follow the desktop's theme with `theme`, drawing the window again when it changes.
    pub fn follow_theme(
        self: &std::sync::Arc<Self>,
        theme: tokio::sync::watch::Receiver<Wishes>,
        runtime: &tokio::runtime::Handle,
    ) {
        let mut follow = theme.clone();
        *self.theme.lock().unwrap_or_else(|e| e.into_inner()) = Some(theme);
        let demo = self.clone();
        runtime.spawn(async move {
            while follow.changed().await.is_ok() {
                demo.changed.send_modify(|n| *n += 1);
            }
        });
    }

    fn refuse(&self) {
        let mut console = self.console.lock().unwrap_or_else(|e| e.into_inner());
        console.insert(
            0,
            ConsoleItem {
                when: ago(0),
                tone: LineTone::Warn,
                text: refused().into(),
            },
        );
        drop(console);
        self.changed.send_modify(|n| *n += 1);
    }

    fn look(&self, name: &str) -> Option<String> {
        self.looks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
    }

    fn set_look(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.looks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_owned(), value.to_owned());
        Ok(())
    }
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopBackend for Demo {
    #[cfg(test)]
    fn extensions(&self) -> Option<&dyn athena_ui::extensions::Extensions> {
        Some(self.extensions.as_ref()?)
    }
    fn record_event(&self, event: athena_api::diagnostics::Event) {
        crate::diagnostics::record(event);
    }
    fn diagnostic_reports(
        &self,
    ) -> (
        athena_api::diagnostics::Report,
        Option<athena_api::diagnostics::Report>,
    ) {
        (crate::diagnostics::report(), None)
    }
    fn identity(&self) -> String {
        "d3m0".repeat(16)
    }
    fn appearance(&self) -> Appearance {
        self.look("appearance")
            .and_then(|id| Appearance::from_id(&id))
            .unwrap_or_default()
    }
    fn set_appearance(&self, appearance: Appearance) -> Result<(), Sentence> {
        self.set_look("appearance", &appearance.id())
    }
    fn accent(&self) -> Accent {
        self.look("accent")
            .and_then(|id| Accent::from_id(&id))
            .unwrap_or_default()
    }
    fn set_accent(&self, accent: Accent) -> Result<(), Sentence> {
        self.set_look("accent", &accent.id())
    }
    fn words(&self) -> Words {
        self.words
    }
    fn languages(&self) -> Option<LanguageChoices> {
        let row = |tag: &str, name: &str, percent, machine| LanguageRow {
            tag: tag.to_owned(),
            name: name.to_owned(),
            percent,
            machine,
            here: percent == 100,
            added: false,
            coming: false,
        };
        Some(LanguageChoices {
            shown: self.words.language().tag().to_owned(),
            rows: vec![
                row("de", "Deutsch", 85, true),
                row("ro", "Română", 100, false),
            ],
            ..Default::default()
        })
    }
    fn language(&self, step: LanguageStep) -> Result<(), Sentence> {
        match step {
            LanguageStep::Look => Ok(()),
            _ => Err(refused()),
        }
    }
    fn updates(&self) -> Option<Updates> {
        Some(Updates {
            running: "0.1.0-pre.5".to_owned(),
            daily: true,
            early: true,
            alone: Some(false),
            stage: UpdateStage::There {
                name: "0.2.0-pre.6".to_owned(),
                page: "https://github.com/axxa-dev/Athena/releases".to_owned(),
                by_hand: None,
            },
        })
    }
    fn update(&self, _step: UpdateStep) -> Result<(), Sentence> {
        Err(refused())
    }
    fn failures(&self) -> Option<Failures> {
        let row = |what: Sentence, minutes, size: &str| FailureRow {
            name: String::new(),
            what,
            when: ago(minutes),
            size: size.to_owned(),
            text: true,
        };
        let window = failures::program("athena-desktop");
        let service = failures::program("athena-daemon");
        let watched = || failures::state(incidents::Status::Watching);
        Some(Failures {
            rows: vec![
                row(
                    sentence!("{program} did not answer", program = window.clone()),
                    190,
                    "612 KiB",
                ),
                row(
                    sentence!("{program} crashed", program = service.clone()),
                    3 * 24 * 60,
                    "1.4 MiB",
                ),
            ],
            folder: None,
            capture: Some(CrashCapture {
                on: true,
                programs: vec![(service, watched()), (window, watched())],
            }),
            endings: Vec::new(),
        })
    }
    fn failure(&self, _step: FailureStep) -> Result<(), Sentence> {
        Err(refused())
    }
    fn failure_text(&self, _name: &str) -> Result<String, Sentence> {
        Err(refused())
    }
    fn preference(&self, name: &str) -> Option<String> {
        self.look(&format!("ui.{name}"))
    }
    fn set_preference(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.set_look(&format!("ui.{name}"), value)
    }
    fn open_url(&self, _url: &str) -> Result<(), Sentence> {
        Err(refused())
    }
    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }
    fn note(&self) -> Option<Sentence> {
        Some(sentence!("Demo · read-only"))
    }
    fn system_dark(&self) -> Option<bool> {
        let theme = self.theme.lock().unwrap_or_else(|e| e.into_inner());
        theme.as_ref().and_then(|theme| theme.borrow().dark)
    }
    fn reduced_motion(&self) -> bool {
        let theme = self.theme.lock().unwrap_or_else(|e| e.into_inner());
        theme.as_ref().is_some_and(|theme| theme.borrow().still)
    }

    fn profile_name(&self) -> String {
        MARK.to_owned()
    }
    fn profile_face(&self) -> Option<Face> {
        Some(gradient(128, (255, 122, 89), (106, 92, 255)))
    }
    fn set_profile_name(&self, _name: &str) -> Result<(), Sentence> {
        Err(refused())
    }
    fn choose_profile_picture(&self) {
        self.refuse();
    }
    fn clear_profile_picture(&self) -> Result<(), Sentence> {
        Err(refused())
    }
    fn reset_identity(&self) -> Result<(), Sentence> {
        Err(refused())
    }

    fn phones(&self) -> Vec<PhoneItem> {
        let phone = |key: &str,
                     name: &str,
                     face: Option<Face>,
                     link: PhoneLink,
                     minutes: u64,
                     target: bool| PhoneItem {
            key: key.repeat(8),
            name: name.to_owned(),
            face,
            presence: Some(if matches!(link, PhoneLink::Open { .. }) {
                DevicePresence::Online
            } else {
                DevicePresence::Offline
            }),
            link,
            seen: sentence!("reached {when}", when = ago(minutes)),
            target,
            paired: true,
            pairing: None,
            here: false,
            computer: false,
        };
        vec![
            phone(
                "a1b2c3d4",
                "Pixel 8",
                Some(gradient(64, (46, 204, 113), (20, 90, 50))),
                PhoneLink::Open {
                    serial: "127.0.0.1:41009".to_owned(),
                },
                0,
                true,
            ),
            phone(
                "e5f60718",
                "Galaxy Tab S9",
                Some(gradient(64, (52, 152, 219), (142, 68, 173))),
                PhoneLink::Off,
                2,
                false,
            ),
            phone("29304a5b", "Spare phone", None, PhoneLink::Off, 120, false),
            phone(
                "6c7d8e9f",
                "Old Moto",
                None,
                PhoneLink::Failed(away()),
                3 * 24 * 60,
                false,
            ),
        ]
    }
    fn add_phone(&self, _code: &str) -> Result<(), Sentence> {
        Err(refused())
    }
    fn connect(&self, _key: &str) {
        self.refuse();
    }
    fn disconnect(&self, _key: &str) {
        self.refuse();
    }
    fn pair(&self, _key: &str) {
        self.refuse();
    }
    fn answer_pairing(&self, _key: &str, _sequence: Option<Vec<u8>>) {
        self.refuse();
    }
    fn forget(&self, _key: &str) -> Result<(), Sentence> {
        Err(refused())
    }
    fn rename(&self, _key: &str, _name: &str) -> Result<(), Sentence> {
        Err(refused())
    }
    fn choose_phone_picture(&self, _key: &str) {
        self.refuse();
    }
    fn clear_phone_picture(&self, _key: &str) -> Result<(), Sentence> {
        Err(refused())
    }
    fn has_own_terminal(&self) -> bool {
        true
    }
    #[cfg(target_os = "linux")]
    fn announces(&self) -> bool {
        true
    }
    fn lending(&self) -> Option<Lending> {
        Some(Lending {
            on: true,
            failed: None,
        })
    }
    fn set_lending(&self, _on: bool) -> Result<(), Sentence> {
        Err(refused())
    }
    fn show_lending(&self) -> Result<(), Sentence> {
        Err(refused())
    }
    fn set_target(&self, _key: &str) {
        self.refuse();
    }

    fn run(&self, _key: &str, _line: &str) -> Result<(), Sentence> {
        Err(refused())
    }
    fn stop_run(&self, _id: u64) {
        self.refuse();
    }
    fn runs(&self) -> Vec<RunItem> {
        let run = |id, line: &str, output: &str, running, code| RunItem {
            id,
            phone: "Pixel 8".to_owned(),
            line: line.to_owned(),
            output: output.into(),
            running,
            code,
            cut: false,
        };
        vec![
            run(4, "logcat -d -b crash", "", true, None),
            run(
                3,
                "adb install app-debug.apk",
                "Performing Streamed Install\nSuccess",
                false,
                Some(0),
            ),
            run(
                2,
                "ls /sdcard",
                "Alarms\nAndroid\nDCIM\nDocuments\nDownload\nMovies\nMusic\nNotifications\nPictures\nPodcasts\nRingtones",
                false,
                Some(0),
            ),
            run(1, "getprop ro.product.model", "Pixel 8", false, Some(0)),
        ]
    }
    fn clear_runs(&self) {
        self.refuse();
    }
    fn console(&self) -> Vec<ConsoleItem> {
        self.console
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|line| line.tone != LineTone::Log)
            .cloned()
            .collect()
    }
    fn clear_console(&self) {
        self.refuse();
    }
    fn logcat(&self) -> Option<String> {
        self.phones()
            .into_iter()
            .find(|phone| phone.target)
            .map(|phone| phone.key)
    }
    fn set_logcat(&self, _key: Option<String>) -> Result<(), Sentence> {
        Err(refused())
    }
    fn log(&self) -> Vec<ConsoleItem> {
        self.console
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|line| line.tone == LineTone::Log)
            .map(|line| ConsoleItem {
                tone: match athena_app::desk::log_tone(&line.text.to_string()) {
                    athena_app::desk::Tone::Bad => LineTone::Bad,
                    athena_app::desk::Tone::Warn => LineTone::Warn,
                    athena_app::desk::Tone::Info => LineTone::Info,
                    _ => LineTone::Log,
                },
                ..line.clone()
            })
            .collect()
    }
    fn clear_log(&self) {
        self.refuse();
    }
}

#[cfg(test)]
mod trial;
#[cfg(test)]
mod tests {
    use super::*;
    use athena_plugin_api::Call;

    #[test]
    fn only_demo_is_a_demo_argument() {
        assert!(parse(&["--demo".into()]).is_ok());
        assert!(parse(&["--demot".into()]).is_ok());
        assert!(parse(&["--demot".into(), "--demo".into()]).is_err());
        assert!(parse(&["--demo".into(), "--demo-x".into()]).is_err());
    }

    #[test]
    fn every_change_is_refused_and_only_the_looks_change() {
        let demo = Demo::new();
        assert_eq!(demo.add_phone("x").unwrap_err(), refused());
        assert_eq!(demo.run("a", "ls").unwrap_err(), refused());
        assert_eq!(demo.reset_identity().unwrap_err(), refused());
        let before = demo.console().len();
        demo.connect("a");
        assert_eq!(demo.console().len(), before + 1);
        demo.set_appearance(Appearance::Nord).unwrap();
        assert_eq!(demo.appearance(), Appearance::Nord);
    }

    /// Draw pages to `XEN_TEST_FRAMES` as PPM, to look at; nothing is asserted on pixels.
    #[test]
    fn page_previews() {
        use athena_ui::native::{Preview, preview};
        let Some(dir) = std::env::var_os("XEN_TEST_FRAMES") else {
            return;
        };
        let mut demo = Demo::new();
        // A language file to see them in, for whoever translates.
        if let Some(file) = std::env::var_os("XEN_TEST_LANGUAGE") {
            demo.words = Words::read(&std::fs::read_to_string(file).unwrap()).unwrap();
        }
        let phones = demo.phones();
        let keys: Vec<_> = phones.iter().map(|phone| phone.key.clone()).collect();
        demo.extensions = trial::shelf(demo.words, &keys);
        let extended = demo.extensions.is_some();
        let demo = std::sync::Arc::new(demo);
        let menu = |n: usize| Preview::Devices {
            menu: phones[n].key.clone(),
        };
        let computer = |menu: &str| Preview::Computer {
            menu: menu.to_owned(),
        };
        let opened = |id: &str, page: &str, calls: &[Call]| Preview::Opened {
            id: format!("ro.athena.{id}"),
            page: page.to_owned(),
            device: Some(phones[0].key.clone()),
            calls: calls.to_vec(),
        };
        let extensions = [
            (Preview::Extensions, "extensions", 640),
            (Preview::Offered(0), "extension-offered", 760),
            (Preview::Offered(1), "extension-licence", 760),
            (Preview::Offered(2), "extension-notice", 760),
            (Preview::Permissions, "permissions", 1300),
            (
                Preview::Extension("ro.athena.apps".into()),
                "extension",
                860,
            ),
            (opened("apps", "apps", &[]), "extension-apps", 900),
            (
                opened(
                    "apps",
                    "apps",
                    &[Call::Pressed("open:com.example.maps".into())],
                ),
                "extension-app",
                900,
            ),
            (
                opened(
                    "apps",
                    "apps",
                    &[
                        Call::Pressed("open:com.example.maps".into()),
                        Call::Pressed("uninstall".into()),
                    ],
                ),
                "extension-asks",
                640,
            ),
            (
                opened("overview", "overview", &[]),
                "extension-overview",
                900,
            ),
            (
                opened("screenshot", "screenshot", &[]),
                "extension-screenshot",
                900,
            ),
        ];
        let pages = [
            (Preview::Console { log: false }, "console-events", 640u32),
            (Preview::Console { log: true }, "console-log", 640),
            (menu(0), "menu-first", 760),
            (menu(2), "menu-last", 640),
            (Preview::Appearance, "appearance", 1100),
            (Preview::Languages, "languages", 760),
            (Preview::Sought("theme".into()), "sought", 640),
            (Preview::Shortcuts, "shortcuts", 760),
            (Preview::Diagnostics, "diagnostics", 900),
            (computer(""), "computer", 1200),
            (Preview::Terminal { menu: true }, "terminal-menu", 640),
            (Preview::Terminal { menu: false }, "terminal", 640),
        ];
        let extensions = extensions.into_iter().filter(|_| extended);
        for (what, name, h) in pages.into_iter().chain(extensions) {
            let w = 1000u32;
            let px = preview(demo.clone(), what, w, h).unwrap();
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for p in px {
                ppm.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8]);
            }
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), ppm).unwrap();
        }
    }
}
