use super::*;
use athena_api::Sentence;
use std::sync::Mutex;

// A deterministic phone, with no network, system services or real permissions.
// Unexpected writes fail instead of silently turning into successful operations.
#[derive(Default)]
pub(super) struct PhoneFixture {
    /// The extensions it has, if any.
    extended: Option<Box<dyn crate::extensions::Extensions>>,
    answers: Mutex<Vec<(DeviceId, Option<Vec<u8>>)>>,
    /// It knows no other device.
    alone: bool,
    look: Mutex<(Appearance, Accent)>,
    requests: Mutex<Vec<DeviceRequest>>,
    sample_app: bool,
    app_link: Mutex<Option<AppLinkRow>>,
    /// A program the first paired device may reach.
    service: Mutex<Option<String>>,
    // Plausible, fictional names for the Play screenshots instead of the tests' markers.
    store: bool,
    icon_reads: std::sync::atomic::AtomicUsize,
    /// What its person reads, and what they did about that.
    words: Mutex<Words>,
    steps: Mutex<Vec<LanguageStep>>,
    /// The one text that may go to the clipboard, and whether what failed was let go.
    copied: Mutex<String>,
    forgotten: Mutex<bool>,
    /// The newer Athena there is, and what was done about it.
    pub(super) updates: Mutex<Option<Updates>>,
    pub(super) update_steps: Mutex<Vec<UpdateStep>>,
    /// What took too long.
    late: Arc<Mutex<Vec<&'static str>>>,
    pub(super) changed: tokio::sync::watch::Sender<u64>,
}
impl Backend for PhoneFixture {
    fn extensions(&self) -> Option<&dyn crate::extensions::Extensions> {
        self.extended.as_deref()
    }
    fn words(&self) -> Words {
        *self.words.lock().unwrap()
    }
    fn updates(&self) -> Option<Updates> {
        self.updates.lock().unwrap().clone()
    }
    fn update(&self, step: UpdateStep) -> Result<(), Sentence> {
        self.update_steps.lock().unwrap().push(step);
        Ok(())
    }
    fn languages(&self) -> Option<LanguageChoices> {
        Some(LanguageChoices {
            shown: self.words().language().tag().to_owned(),
            rows: vec![LanguageRow {
                tag: "ro".into(),
                name: "Română".into(),
                percent: 60,
                machine: true,
                here: false,
                coming: false,
                added: false,
            }],
            ..Default::default()
        })
    }
    fn language(&self, step: LanguageStep) -> Result<(), Sentence> {
        self.steps.lock().unwrap().push(step);
        Ok(())
    }
    fn failures(&self) -> Option<Failures> {
        let row = FailureRow {
            name: "panic-athena-phone-1".into(),
            what: t!("{program} had an error of its own", program = "Athena"),
            when: t!("just now"),
            size: "12 KiB".into(),
            text: true,
        };
        let ending = EndingRow {
            what: t!("Android needed the memory"),
            when: t!("just now"),
            detail: None,
        };
        let gone = *self.forgotten.lock().unwrap();
        Some(Failures {
            rows: Vec::from_iter((!gone).then_some(row)),
            endings: vec![ending],
            ..Default::default()
        })
    }
    fn failure(&self, step: FailureStep) -> Result<(), Sentence> {
        *self.forgotten.lock().unwrap() = step == FailureStep::Forget;
        Ok(())
    }
    fn failure_text(&self, name: &str) -> Result<String, Sentence> {
        Ok(format!("text of {name}"))
    }
    fn watchdog(&self) -> Option<Arc<incidents::Watchdog>> {
        let late = self.late.clone();
        let limit = Duration::from_millis(50);
        Some(Arc::new(incidents::Watchdog::new(limit, move |what, _| {
            late.lock().unwrap().push(what);
        })))
    }
    fn terminal_picker(&self, voice: bool) -> Option<String> {
        Some(if voice { "voice" } else { "file" }.to_owned())
    }
    fn network(&self) -> Option<NetworkChoices> {
        Some(NetworkChoices {
            reach: NetworkChoices::LAN.into(),
            listen: String::new(),
            relay: String::new(),
            discoverable: false,
            addresses: vec!["fixture-local".into(), "fixture-local".into()],
        })
    }
    fn identity(&self) -> String {
        if self.store { "Pixel" } else { "Test identity" }.into()
    }
    fn host_on(&self) -> bool {
        true
    }
    fn set_host(&self, _: bool) -> Result<(), Sentence> {
        panic!("unexpected host change")
    }
    fn connect_code(&self) -> Option<String> {
        Some("test fixture".into())
    }
    fn endpoints(&self) -> Vec<String> {
        Vec::new()
    }
    fn devices(&self) -> Vec<DeviceRow> {
        if self.alone {
            return Vec::new();
        }
        ["Studio", "Notebook"]
            .map(|name| DeviceRow {
                id: DeviceId(name.into()),
                who: name.into(),
                face: None,
                left: t!("Always"),
                always: true,
                seconds_left: None,
                since: 0,
                services: (self.service.lock().unwrap().iter())
                    .filter(|_| name == "Studio")
                    .map(|service| ServiceRow {
                        name: service.clone(),
                        left: t!("Until revoked"),
                    })
                    .collect(),
            })
            .into()
    }
    fn revoke_service(&self, device: &DeviceId, service: &str) -> Result<(), Sentence> {
        assert_eq!(device.0, "Studio");
        self.service.lock().unwrap().take_if(|kept| kept == service);
        Ok(())
    }
    fn revoke_device(&self, _: &DeviceId) -> Result<(), Sentence> {
        panic!("unexpected revocation")
    }
    fn device_requests(&self) -> Vec<DeviceRequest> {
        self.requests.lock().unwrap().clone()
    }
    fn answer_pairing(&self, id: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), Sentence> {
        self.answers.lock().unwrap().push((id.clone(), sequence));
        Ok(())
    }
    fn apps(&self) -> Vec<AppRow> {
        if !self.sample_app {
            return Vec::new();
        }
        let (label, package) = self.sample();
        vec![AppRow {
            id: AppId("fixture".into()),
            label,
            package,
            place: None,
            left: t!("Always"),
            always: true,
            seconds_left: None,
            since: 0,
            apis: vec![],
        }]
    }
    fn revoke_app(&self, _: &AppId) -> Result<(), Sentence> {
        panic!("unexpected revocation")
    }
    fn app_links(&self) -> Vec<AppLinkRow> {
        self.app_link.lock().unwrap().iter().cloned().collect()
    }
    fn revoke_app_link(&self, link: &AppLinkRow) -> Result<(), Sentence> {
        self.app_link.lock().unwrap().take_if(|kept| kept == link);
        Ok(())
    }
    fn app_requests(&self) -> Vec<AppRequest> {
        if !self.sample_app {
            return Vec::new();
        }
        let (label, package) = self.sample();
        vec![AppRequest {
            id: AppId("fixture".into()),
            signed_by: if self.store {
                label.clone()
            } else {
                "test".into()
            },
            label,
            package,
            place: None,
            apis: vec![],
        }]
    }
    fn app_icon(&self, package: &str) -> Option<bytes::Bytes> {
        assert_eq!(package, self.sample().1);
        self.icon_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // A fictional app has no icon of its own: the store pictures must not show Athena's mark as another's.
        (!self.store)
            .then(|| bytes::Bytes::from_static(include_bytes!("../../../../assets/app/mark.png")))
    }
    fn allow_app(&self, _: &AppId, _: Allow) -> Result<(), Sentence> {
        panic!("unexpected grant")
    }
    fn dismiss_app(&self, _: &AppId) {
        panic!("unexpected dismissal")
    }
    fn activity(&self) -> Vec<ActivityRow> {
        vec![ActivityRow {
            tone: Tone::Good,
            what: t!("Connected"),
            who: "Studio".into(),
            detail: Some(t!("Session started").into()),
            when: t!("Now"),
            count: 1,
        }]
    }
    fn copy(&self, text: &str) -> Result<(), Sentence> {
        assert!(text.starts_with("text of "), "unexpected copy");
        text.clone_into(&mut self.copied.lock().unwrap());
        Ok(())
    }
    fn reduced_motion(&self) -> bool {
        true
    }
    fn appearance(&self) -> Appearance {
        self.look.lock().unwrap().0
    }
    fn set_appearance(&self, page: Appearance) -> Result<(), Sentence> {
        self.look.lock().unwrap().0 = page;
        Ok(())
    }
    fn accent(&self) -> Accent {
        self.look.lock().unwrap().1
    }
    fn set_accent(&self, accent: Accent) -> Result<(), Sentence> {
        self.look.lock().unwrap().1 = accent;
        Ok(())
    }
    fn service(&self) -> Option<ServiceInfo> {
        Some(ServiceInfo {
            runs_as: t!("Running as shell"),
            apis: vec!["Local".into()],
            clients: vec![],
        })
    }
    fn stop_service(&self) -> Result<(), Sentence> {
        panic!("unexpected service change")
    }
    fn start_service(&self, _: StartMethod) -> Result<(), Sentence> {
        panic!("unexpected service change")
    }
    fn start_progress(&self) -> Option<Sentence> {
        None
    }
    fn adb_paired(&self) -> bool {
        false
    }
    fn root_available(&self) -> bool {
        false
    }
    fn begin_pairing(&self) -> Result<(), Sentence> {
        panic!("unexpected service pairing")
    }
    fn service_command(&self) -> String {
        String::new()
    }
    fn flag(&self, flag: Flag) -> bool {
        flag.default()
    }
    fn set_flag(&self, _: Flag, _: bool) -> Result<(), Sentence> {
        panic!("unexpected flag change")
    }
    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }
}
impl PhoneFixture {
    pub(super) fn with(extensions: impl crate::extensions::Extensions + 'static) -> Self {
        Self {
            extended: Some(Box::new(extensions)),
            ..Default::default()
        }
    }
    fn sample(&self) -> (String, String) {
        let (label, package) = if self.store {
            ("Shell Tools", "app.shelltools")
        } else {
            ("App", "example.fixture")
        };
        (label.into(), package.into())
    }
}
#[test]
fn circular_mask_preserves_center_alpha_and_cuts_the_corners() {
    let image = Assets::circle(16, vec![172; 16 * 16 * 4]).unwrap();
    let pixels = image.resource().bytes();
    assert_eq!(pixels[3], 0);
    assert_eq!(pixels[(8 * 16 + 8) * 4 + 3], 172);
    assert_eq!(pixels[(2 * 16 + 2) * 4 + 3], pixels[(13 * 16 + 13) * 4 + 3]);
    assert!((1..172).contains(&pixels[(2 * 16 + 2) * 4 + 3]));
}
#[test]
fn the_window_is_drawn_again_at_a_change_of_either_part() {
    use tokio::sync::watch;
    let (allowed, devices) = (watch::channel(0u64).0, watch::channel(0u64).0);
    let (drawn, draws) = std::sync::mpsc::channel();
    let changes = vec![allowed.subscribe(), devices.subscribe()];
    let _watch = Watch::new(changes, move || drawn.send(()).unwrap());
    let soon = Duration::from_secs(10);
    devices.send_modify(|n| *n += 1);
    draws.recv_timeout(soon).unwrap();
    allowed.send_modify(|n| *n += 1);
    draws.recv_timeout(soon).unwrap();
    // One part that is gone does not silence the other.
    drop(allowed);
    devices.send_modify(|n| *n += 1);
    draws.recv_timeout(soon).unwrap();
}
#[test]
fn a_program_a_paired_device_reaches_is_shown_under_it_and_taken_back() {
    let phone = Arc::new(PhoneFixture::default());
    *phone.service.lock().unwrap() = Some("notes".into());
    let mut app = App::new(phone.clone(), None).unwrap();
    app.go(Page::Connect);
    let shown = frame(&mut app, 4000.).text;
    assert_eq!(shown.matches("Reaches notes").count(), 1, "{shown}");
    app.apply(Action::RevokeService(
        DeviceId("Studio".into()),
        "notes".into(),
    ));
    assert!(!frame(&mut app, 4000.).text.contains("Reaches notes"));
}
#[test]
fn what_an_app_may_open_on_a_device_is_shown_and_taken_back() {
    let phone = Arc::new(PhoneFixture::default());
    let (label, package) = phone.sample();
    let link = AppLinkRow {
        app: AppId("fixture".into()),
        label,
        package,
        device: "key".into(),
        device_name: "Lab".into(),
        service: "notes".into(),
        offered: false,
        everywhere: false,
    };
    *phone.app_link.lock().unwrap() = Some(link.clone());
    let mut app = App::new(phone.clone(), None).unwrap();
    app.go(Page::Access);
    app.access = AccessTab::Apps;
    assert!(frame(&mut app, 1800.).text.contains("notes on Lab"));
    app.apply(Action::RevokeAppLink(link.clone()));
    assert!(!frame(&mut app, 1800.).text.contains("notes on Lab"));

    let every = AppLinkRow {
        everywhere: true,
        device: String::new(),
        device_name: String::new(),
        ..link.clone()
    };
    *phone.app_link.lock().unwrap() = Some(every);
    app.go(Page::Access);
    let shown = frame(&mut app, 1800.).text;
    assert!(shown.contains("notes, all your devices"));

    let offered = AppLinkRow {
        offered: true,
        ..link
    };
    *phone.app_link.lock().unwrap() = Some(offered);
    app.go(Page::Access);
    let shown = frame(&mut app, 1800.).text;
    assert!(shown.contains("Apps your devices reach") && shown.contains("notes, from Lab"));
    assert!(!shown.contains("Apps that reach your devices"));
}
#[test]
fn app_requests_and_grants_share_a_decoded_launcher_icon() {
    let phone = Arc::new(PhoneFixture {
        sample_app: true,
        ..Default::default()
    });
    let mut app = App::new(phone.clone(), None).unwrap();
    app.go(Page::Access);
    app.access = AccessTab::Apps;
    for _ in 0..2 {
        let scene = frame(&mut app, 1800.);
        let ids = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                xen::Primitive::Image { rect, image, .. } if rect.w == 44. && rect.h == 44. => {
                    Some(image.resource().id())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], ids[1]);
    }
    assert_eq!(
        phone.icon_reads.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}
#[test]
fn narrow_hero_preserves_source_aspect_ratio() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    let scene = frame(&mut app, 780.);
    let rect = scene
        .primitives
        .iter()
        .find_map(|p| match p {
            xen::Primitive::Image { rect, image, .. }
                if image.resource().id() == app.assets.hero.resource().id() =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .unwrap();
    let (w, h) = app.assets.hero.size();
    assert!((rect.w / rect.h - w as f32 / h as f32).abs() < 0.001);
}
#[test]
fn listen_options_are_collapsed_until_requested_and_never_duplicated() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Device);
    let mut scene = frame(&mut app, 6000.);
    assert!(!scene.text.contains("fixture-local"));
    let id = app
        .actions
        .current
        .iter()
        .find(|(_, a)| *a == Action::Expand("listen".into()))
        .unwrap()
        .0;
    app.event(id, UiEvent::Press);
    scene = frame(&mut app, 6000.);
    assert_eq!(scene.text.matches("fixture-local").count(), 1);
    app.event(scene.key_target(Key::Back).unwrap(), UiEvent::Press);
    assert!(!frame(&mut app, 6000.).text.contains("fixture-local"));
}
/// What failed is listed with its words, its text goes to the clipboard, and all of it goes only once that is confirmed.
#[test]
fn a_failure_is_copied_and_let_go() {
    let phone = Arc::new(PhoneFixture::default());
    let mut app = App::new(phone.clone(), None).unwrap();
    app.go(Page::Diagnostics);
    let shown = frame(&mut app, 6000.).text;
    assert!(shown.contains("Athena had an error of its own") && shown.contains("12 KiB"));
    assert!(shown.contains("How Android ended Athena") && shown.contains("memory"));
    assert!(!shown.contains("minidump"), "there are none on a phone");
    app.apply(Action::CopyFailure("panic-athena-phone-1".into()));
    assert_eq!(
        *phone.copied.lock().unwrap(),
        "text of panic-athena-phone-1"
    );
    let forget = Action::Failure(FailureStep::Forget);
    app.apply(forget.clone().confirm(t!("Sure?")));
    assert!(!*phone.forgotten.lock().unwrap());
    app.apply(forget);
    assert!(*phone.forgotten.lock().unwrap());
    assert!(!frame(&mut app, 6000.).text.contains("12 KiB"));
}
/// The window's thread is watched while it works and at no other time.
#[test]
fn a_frame_that_does_not_end_is_noticed_and_a_window_at_rest_is_not() {
    use xen::Render;
    let phone = Arc::new(PhoneFixture::default());
    let mut app = App::new(phone.clone(), None).unwrap();
    let late = Duration::from_millis(150);
    app.frame_started();
    frame(&mut app, 6000.);
    app.frame_finished();
    std::thread::sleep(late);
    assert_eq!(*phone.late.lock().unwrap(), Vec::<&str>::new());
    app.frame_started();
    std::thread::sleep(late);
    app.frame_finished();
    assert_eq!(*phone.late.lock().unwrap(), ["a frame"]);
}
/// A page is in English until the file is there, and then in that language without being opened again.
#[test]
fn a_page_turns_to_the_language_of_its_person_and_the_choice_of_one_is_handed_on() {
    let phone = Arc::new(PhoneFixture::default());
    let mut app = App::new(phone.clone(), None).unwrap();
    app.go(Page::Device);
    let shown = frame(&mut app, 6000.).text;
    assert!(shown.contains("Automatic · English") && shown.contains("T H I S   P H O N E"));
    let file = r#"msgid ""
msgstr ""
"Language: ro\n"

msgid "Automatic · {language}"
msgstr "Automat · {language}"

msgid "This phone"
msgstr "Acest telefon"

msgid "machine translated"
msgstr "tradusă automat"
"#;
    *phone.words.lock().unwrap() = Words::read(file).unwrap();
    assert!(frame(&mut app, 6000.).text.contains("Automatic · English"));
    phone.changed.send_modify(|n| *n += 1);
    let shown = frame(&mut app, 6000.).text;
    assert!(shown.contains("Automat · Română") && shown.contains("A C E S T   T E L E F O N"));
    // What nobody translated stays as it is.
    assert!(shown.contains("Appearance"));

    // Whoever opens the page wants to see what there is now, and may have one without using it.
    app.go(Page::Languages);
    let shown = frame(&mut app, 6000.).text;
    assert!(shown.contains("Not downloaded · 60%") && shown.contains("automat"));
    let english = LanguageStep::Use(Some("en".into()));
    let action = Action::Language(english.clone());
    assert!(app.actions.current.iter().any(|(_, a)| *a == action));
    app.apply(action);
    assert_eq!(*phone.steps.lock().unwrap(), [LanguageStep::Look, english]);
    let fetch = Action::Language(LanguageStep::Fetch("ro".into()));
    assert!(app.actions.current.iter().any(|(_, a)| *a == fetch));
}
#[test]
fn a_menu_covers_the_page_without_moving_it_and_closes_on_a_choice_outside_or_back() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Appearance);
    let motion = || Action::Expand("motion".into());
    let id = |app: &App, action: &Action| {
        let found = app.actions.current.iter().find(|(_, a)| a == action);
        found.map(|(id, _)| *id)
    };
    frame(&mut app, 6000.);
    let limit = app.limit;
    let other = Motion::ALL.into_iter().find(|m| *m != app.motion).unwrap();
    for close in ["choice", "outside", "back"] {
        let opener = id(&app, &motion()).unwrap();
        app.event(opener, UiEvent::Press);
        let scene = frame(&mut app, 6000.);
        assert_eq!(app.limit, limit, "the page keeps its height");
        assert_eq!(scene.scroll_target(20., 20.), None, "and its place");
        let target = match close {
            "choice" => id(&app, &Action::Motion(other)).unwrap(),
            "outside" => scene.target(5., 5.).unwrap(),
            _ => scene.key_target(Key::Back).unwrap(),
        };
        assert!(app.event(target, UiEvent::Press));
        assert!(app.expanded.is_none(), "{close}");
        frame(&mut app, 6000.);
        assert!(id(&app, &Action::Motion(other)).is_none());
        assert_eq!(app.page, Page::Appearance);
    }
    assert_eq!(app.motion, other);
}
pub(super) fn frame(app: &mut App, h: f32) -> Scene<u64> {
    let mut scene = Scene::default();
    let bounds = Rect::new(0., 0., 390., h);
    scene.reset(bounds);
    app.render(&mut scene, bounds);
    scene
}
#[test]
fn a_page_of_ones_own_is_typed_or_pasted_and_waits_while_another_is_chosen() {
    let phone = Arc::new(PhoneFixture::default());
    let mut app = App::new(phone.clone(), None).unwrap();
    app.go(Page::Device);
    let enter = |app: &mut App, field: Field, text: &str| {
        app.apply(Action::Edit(field, text.to_owned()));
        app.apply(Action::Submit);
        let refused = app.field.take().is_some();
        frame(app, 6000.);
        (phone.look.lock().unwrap().0, refused)
    };
    enter(&mut app, Field::Page(Shade::Background), "#fffbf0");
    let own = app.own.unwrap();
    assert_eq!(phone.appearance(), Appearance::Own(own));
    assert_eq!(own.background, 0xfffbf0);
    // The text of the dark page that was there cannot be read on it.
    assert!(!own.is_legible());
    let (page, _) = enter(&mut app, Field::Page(Shade::Text), "201a10");
    let Appearance::Own(both) = page else {
        panic!("{page:?}")
    };
    assert_eq!((both.background, both.text), (0xfffbf0, 0x201a10));
    for (field, wrong) in [(Field::Page(Shade::Text), "blue"), (Field::Theme, "{}")] {
        assert_eq!(enter(&mut app, field, wrong), (page, true));
    }

    let given = r##"{"name":"Purple","bg":"#1a1025","fg":"#eee6ff","accent":"#b48cff"}"##;
    let (page, refused) = enter(&mut app, Field::Theme, given);
    assert!(!refused);
    assert_eq!(phone.accent(), Accent::Custom((0xb4, 0x8c, 0xff)));
    assert_eq!(app.own.map(|own| own.background), Some(0x1a1025));
    app.apply(Action::Appearance(Appearance::Paper));
    assert_eq!(phone.appearance(), Appearance::Paper);
    assert_eq!(app.own.map(Appearance::Own), Some(page));
}
#[test]
fn whoever_has_no_device_is_told_how_one_is_added() {
    let told = |alone| {
        let phone = PhoneFixture {
            alone,
            ..Default::default()
        };
        let mut app = App::new(Arc::new(phone), None).unwrap();
        frame(&mut app, 6000.);
        let site = Action::Url("https://athena.axxa.dev/".to_owned());
        app.actions.current.iter().any(|(_, one)| *one == site)
    };
    assert!(told(true));
    assert!(!told(false));
}
#[test]
fn input_identity_survives_frames_but_rejects_replaced_fields_and_sessions() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Access);
    app.apply(Action::Edit(Field::Rename("one".into()), "a".into()));
    let old = app.editor().unwrap().0;
    app.apply(Action::Edit(Field::Rename("two".into()), "b".into()));
    let current = app.editor().unwrap().0;
    assert_ne!(old, current);
    assert!(!app.event(old, UiEvent::Input(Input::Blur)));
    assert_eq!(app.editor().unwrap().1.text(), "b");
    app.go(Page::Terminal);
    let (live, mut io) = live::Live::mobile(None, (30, 50));
    app.live = Some(live);
    app.apply(Action::Terminal(TermKey::Keyboard));
    let draft = app.editor().unwrap().0;
    app.editor().unwrap().1.insert("a界");
    for height in [810., 372., 810.] {
        frame(&mut app, height);
        assert_eq!(app.editor().unwrap().0, draft);
    }
    assert!(!app.event(current, UiEvent::Input(Input::Dismiss)));
    assert_eq!(app.editor().unwrap().1.text(), "a界");
    let (mut second, _other) = live::Live::mobile(None, (30, 50));
    second.press(TermKey::Keyboard).unwrap();
    app.live = Some(second);
    assert!(!app.event(draft, UiEvent::Input(Input::Submit)));
    assert_ne!(app.editor().unwrap().0, draft);
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, athena_api::shell::Keys::Resized { .. }));
    }
}

#[test]
fn headless_routes_pointer_and_unicode_input_to_the_rendered_field() {
    use xen::{Headless, KeyValue, Keystroke, NamedKey};
    let app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    let mut window = Headless::new(app, 390, 810);
    window.frame();
    window.click(145., 780.);
    window.frame();
    assert_eq!(window.app().page, Page::Access);
    press(window.app_mut(), Action::Edit(Field::Search, String::new()));
    window.frame();
    window.type_text("e\u{301}界");
    window.key(Keystroke::new(KeyValue::Named(NamedKey::Backspace)));
    assert_eq!(window.app().query, "e\u{301}");
    window.key(Keystroke::new(KeyValue::Named(NamedKey::Backspace)));
    assert_eq!(window.app().query, "");
}

#[test]
fn target_picker_blocks_the_shell_and_closes_without_losing_the_draft() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (live, mut io) = live::Live::mobile(None, (30, 50));
    app.live = Some(live);
    app.apply(Action::Terminal(TermKey::Keyboard));
    let (draft, editor) = app.editor().unwrap();
    editor.insert("pending");
    for outside in [true, false] {
        press(&mut app, Action::Expand("targets".into()));
        let menu = frame(&mut app, 810.);
        assert!(app.editor().is_none());
        assert!(!app.event(draft, UiEvent::Input(Input::Submit)));
        assert_eq!(menu.scroll_target(180., 480.), None);
        let close = if outside {
            menu.target(349., 775.).unwrap()
        } else {
            menu.key_target(Key::Back).unwrap()
        };
        assert!(app.event(close, UiEvent::Press));
        assert!(!app.targets_open());
        assert_eq!(app.page, Page::Terminal);
        app.apply(Action::Terminal(TermKey::Keyboard));
        assert_eq!(app.editor().unwrap().1.text(), "pending");
    }
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, athena_api::shell::Keys::Resized { .. }));
    }
}

#[test]
fn keyboard_shortcut_repeat_does_not_toggle_or_leak_into_the_session() {
    use xen::{KeyValue, Keystroke, Modifiers};
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (live, mut io) = live::Live::new(None, (20, 40));
    app.live = Some(live);
    let key =
        Keystroke::new(KeyValue::Character("E")).modifiers(Modifiers::CONTROL | Modifiers::SHIFT);
    assert!(app.key(&key));
    assert!(app.key(&key.repeat(true)));
    assert!(app.live.as_ref().unwrap().active(TermKey::Compose));
    assert!(!app.key(&Keystroke::new(KeyValue::Character("a"))));
    assert!(!app.key_up(&key));
    assert!(io.keys.try_recv().is_err());
}

pub(super) fn press(app: &mut App, a: Action) {
    let scene = frame(app, 810.);
    let id = app
        .actions
        .current
        .iter()
        .find(|(_, value)| *value == a)
        .expect("command must be visible")
        .0;
    assert!(scene.controls().any(|c| c == id));
    app.event(id, UiEvent::Press);
}
#[test]
fn system_back_unwinds_dialog_editor_and_route_before_arming_exit() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    let back = |app: &mut App| {
        let id = frame(app, 810.).key_target(Key::Back).unwrap();
        app.event(id, UiEvent::Press);
    };
    app.go(Page::Access);
    app.apply(Action::Edit(Field::Search, String::new()));
    back(&mut app);
    assert!(app.editor().is_none());
    assert_eq!(app.page, Page::Access);
    app.go(Page::Device);
    app.go(Page::About);
    app.go(Page::Licences);
    app.apply(Action::Confirm(
        t!("Cancel me?"),
        Box::new(Action::Host(false)),
    ));
    back(&mut app);
    assert!(app.confirm.is_none());
    assert_eq!(app.page, Page::Licences);
    for wanted in [Page::About, Page::Device, Page::Access, Page::Connect] {
        back(&mut app);
        assert_eq!(app.page, wanted);
        assert!(app.exit_until.is_none());
        assert!(app.take_window_command().is_none());
    }
    back(&mut app);
    assert!(app.take_window_command().is_none());
    let scene = frame(&mut app, 810.);
    assert!(scene.next_frame().is_some());
    capture(&scene, "BackConfirm", 810);
    app.exit_until = Some(std::time::Instant::now() - Duration::from_secs(1));
    back(&mut app);
    assert!(app.take_window_command().is_none());
    app.focus_changed(false);
    back(&mut app);
    assert!(app.take_window_command().is_none());
    app.go(Page::Access);
    app.go(Page::Device);
    app.go(Page::Access);
    back(&mut app);
    assert_eq!(app.page, Page::Connect);
    assert!(app.exit_until.is_none());
    back(&mut app);
    assert!(app.take_window_command().is_none());
    back(&mut app);
    assert!(app.take_window_command() == Some(xen::WindowCommand::Close));
    assert!(app.take_window_command().is_none());
}
fn capture(scene: &Scene<u64>, name: &str, height: u32) {
    if let Some(dir) = std::env::var_os("XEN_TEST_FRAMES") {
        let mut raster = xen::Raster::new();
        raster.prepare(scene, 1.);
        let mut px = vec![0; 390 * height as usize];
        raster.software(&mut px, 390, height);
        let rgb: Vec<_> = px
            .into_iter()
            .flat_map(|v| {
                let [_, r, g, b] = v.to_be_bytes();
                [r, g, b]
            })
            .collect();
        image::save_buffer(
            std::path::Path::new(&dir).join(format!("{name}.png")),
            &rgb,
            390,
            height,
            image::ColorType::Rgb8,
        )
        .unwrap();
    }
}
#[test]
fn cancelled_switch_keeps_the_session_and_default_shell_forwards_direct_input() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (live, io) = live::Live::mobile(None, (30, 50));
    app.live = Some(live);
    app.apply(Action::Terminal(TermKey::Keyboard));
    app.editor().unwrap().1.insert("keep this");
    app.apply(Action::Preference("terminal.shell", "default").confirm(t!("Switch?")));
    app.apply(Action::Cancel);
    assert_eq!(app.editor().unwrap().1.text(), "keep this");
    assert!(!io.keys.is_closed());
    let (mut direct, mut raw) = live::Live::new(None, (30, 50));
    assert!(raw.session.is_none());
    direct.press(TermKey::Keyboard).unwrap();
    direct.editor(false).unwrap().insert("z");
    direct.edited(Input::Type).unwrap();
    assert_eq!(
        raw.keys.try_recv().unwrap(),
        athena_api::shell::Keys::Typed(b"z".to_vec())
    );
}

#[test]
fn mobile_history_recalls_into_the_session_without_opening_a_command_page() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (mut live, mut io) = live::Live::mobile(None, (30, 50));
    live.recent.push_back("echo previous".to_owned());
    app.live = Some(live);
    let closed = frame(&mut app, 810.);
    app.event(closed.control_at(247., 775.).unwrap(), UiEvent::Press);
    let scene = frame(&mut app, 436.);
    assert!(!app.commands && app.field.is_none());
    let id = app
        .actions
        .current
        .iter()
        .find(|(_, a)| matches!(a,Action::Suggest(s) if s=="echo previous"))
        .unwrap()
        .0;
    assert!(scene.controls().any(|c| c == id));
    app.event(id, UiEvent::Press);
    assert_eq!(app.editor().unwrap().1.text(), "echo previous");
    assert_eq!(app.editor().unwrap().1.kind, InputKind::Draft);
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, athena_api::shell::Keys::Resized { .. }));
    }
}

#[test]
fn mobile_pm_completion_edits_the_same_draft_without_a_transport_write() {
    for simple in [false, true] {
        let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
        app.go(Page::Terminal);
        let (live, mut io) = live::Live::mobile(None, (30, 50));
        app.live = Some(live);
        app.apply(if simple {
            Action::PlainInput
        } else {
            Action::Terminal(TermKey::Keyboard)
        });
        let (target, editor) = app.editor().unwrap();
        editor.insert("pm");
        assert!(app.event(target, UiEvent::Input(Input::Type)));
        let scene = frame(&mut app, 436.);
        let id = app
            .actions
            .current
            .iter()
            .find(|(_, a)| matches!(a,Action::Suggest(s) if s=="pm list users"))
            .unwrap()
            .0;
        assert!(scene.controls().any(|c| c == id));
        app.event(id, UiEvent::Press);
        assert!(app.field.is_none());
        let e = app.editor().unwrap().1;
        assert_eq!(e.text(), "pm list users");
        assert_eq!(e.selection(), (13, 13));
        while let Ok(event) = io.keys.try_recv() {
            assert!(matches!(event, athena_api::shell::Keys::Resized { .. }));
        }
    }
}

#[test]
fn speech_replaces_only_the_selection_and_never_submits_or_crosses_sessions() {
    let (mut live, mut io) = live::Live::mobile(None, (20, 40));
    let backend = PhoneFixture::default();
    live.press(TermKey::Keyboard).unwrap();
    let editor = live.editor(false).unwrap();
    editor.insert("before old after");
    editor.select(7, 10);
    live.pick(&backend, true).unwrap();
    live.picked("other:=wrong").unwrap();
    assert_eq!(live.editor(false).unwrap().text(), "before old after");
    live.picked("voice:=nou").unwrap();
    assert_eq!(live.editor(false).unwrap().text(), "before nou after");
    live.pick(&backend, false).unwrap();
    live.picked("file:+AP8AJCgp").unwrap();
    live.pick(&backend, false).unwrap();
    assert!(!live.picking());
    assert!(io.keys.try_recv().is_err());
}

#[test]
fn phone_command_has_no_remote_input_until_run_and_keeps_a_rejected_draft() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (live, mut io) = live::Live::mobile(None, (30, 50));
    app.live = Some(live);
    let closed = frame(&mut app, 810.);
    app.event(closed.control_at(349., 775.).unwrap(), UiEvent::Press);
    let (draft, editor) = app.editor().unwrap();
    editor.insert("echo Ω");
    assert!(app.event(draft, UiEvent::Input(Input::Type)));
    let glyph = |scene: &Scene<u64>| {
        scene
            .primitives
            .iter()
            .find_map(|p| match p {
                xen::Primitive::Text { y, range, .. } if &scene.text[range.clone()] == "Ω" => {
                    Some(*y)
                }
                _ => None,
            })
            .expect("draft glyph missing from the rendered scene")
    };
    let before = glyph(&frame(&mut app, 372.));
    assert!((240.0..300.0).contains(&before));
    app.editor().unwrap().1.select(0, 4);
    assert!(app.event(draft, UiEvent::Input(Input::Submit)));
    assert_eq!(glyph(&frame(&mut app, 372.)), before);
    assert_eq!(app.editor().unwrap().1.selection(), (0, 4));
    assert_eq!(app.editor().unwrap().1.text(), "echo Ω");
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, athena_api::shell::Keys::Resized { .. }));
    }
}

#[test]
fn terminal_colors_and_wide_cells_survive_split_utf8_and_fallback() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (mut live, io2) = live::Live::open(
        None,
        (30, 50),
        Some(athena_api::shell::managed::Session::new(1)),
    );
    live.press(TermKey::Keyboard).unwrap();
    app.live = Some(live);
    (io2.output)(b"\x1eATH0000000000000001:0\x1f");
    for byte in
        "\x1b[31mA\x1b[38;5;46m中\x1b[38;2;25;150;230mZ\x1b[0m\r\n日本語 한글 e\u{301} ășț  "
            .as_bytes()
    {
        (io2.output)(std::slice::from_ref(byte));
    }
    let scene = frame(&mut app, 436.);
    let pos = |value: &str| {
        scene
            .primitives
            .iter()
            .find_map(|p| match p {
                xen::Primitive::Text {
                    x, color, range, ..
                } if &scene.text[range.clone()] == value => Some((*x, *color)),
                _ => None,
            })
            .unwrap()
    };
    let (a, red) = pos("A");
    let (c, green) = pos("中");
    let (z, blue) = pos("Z");
    assert_eq!((red, green, blue), (0xe06c75, 0x00ff00, 0x1996e6));
    assert!(((z - c) - 2. * (c - a)).abs() < 0.01);
    capture(&scene, "TerminalUnicode", 436);
}

#[test]
fn twenty_commands_keep_editor_and_late_results_keep_the_next_draft() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (live, mut io) = live::Live::open(
        None,
        (30, 50),
        Some(athena_api::shell::managed::Session::new(1)),
    );
    app.live = Some(live);
    let done = b"\x1eATH0000000000000001:0\x1f";
    (io.output)(done);
    app.apply(Action::Terminal(TermKey::Keyboard));
    let (draft, editor) = app.editor().unwrap();
    editor.insert("echo 0");
    for i in 1..=20 {
        assert!(app.event(draft, UiEvent::Input(Input::Submit)));
        let next = format!("echo {i}");
        assert_eq!(app.editor().unwrap().1.text(), "");
        app.editor().unwrap().1.insert(&next);
        assert!(app.event(draft, UiEvent::Input(Input::Type)));
        (io.output)(done);
        frame(&mut app, 436.);
        assert_eq!(app.editor().unwrap().1.text(), next);
        let mut sends = 0;
        while let Ok(event) = io.keys.try_recv() {
            if matches!(event, athena_api::shell::Keys::Typed(_)) {
                sends += 1;
            }
        }
        assert_eq!(sends, 1);
    }
}

#[test]
fn phone_live_keyboard_uses_the_grid_not_the_command_history() {
    use athena_api::shell::Keys;
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Terminal);
    let (live, mut io) = live::Live::open(
        None,
        (30, 50),
        Some(athena_api::shell::managed::Session::new(1)),
    );
    app.live = Some(live);
    let done_record = b"\x1eATH0000000000000001:0\x1f";
    (io.output)(done_record);
    let closed = frame(&mut app, 810.);
    assert!(app.editor().is_none());
    capture(&closed, "TerminalClosed", 810);
    app.event(closed.control_at(349., 775.).unwrap(), UiEvent::Press);
    let (target, editor) = app.editor().unwrap();
    assert_eq!(editor.kind, InputKind::Draft);
    assert!(app.event(target, UiEvent::Input(Input::Dismiss)));
    assert!(app.editor().is_none());
    let closed = frame(&mut app, 810.);
    app.event(closed.control_at(301., 775.).unwrap(), UiEvent::Press);
    let (draft, editor) = app.editor().unwrap();
    editor.insert("Salut, lume! Acest mesaj ramane local pana la Enter.");
    assert!(app.event(draft, UiEvent::Input(Input::Type)));
    let scene = frame(&mut app, 436.);
    assert!(scene.text.contains("Salut, lume!"));
    assert!(!scene.text.contains("Enter command"));
    capture(&scene, "TerminalDraft", 436);
    assert!(
        app.actions
            .current
            .iter()
            .any(|(_, a)| *a == Action::Attach)
    );
    assert!(
        app.actions
            .current
            .iter()
            .any(|(_, a)| *a == Action::Dictate)
    );
    assert!(app.event(draft, UiEvent::Input(Input::Dismiss)));
    assert!(app.editor().is_none());
    let restored = frame(&mut app, 810.);
    app.event(restored.target(180., 480.).unwrap(), UiEvent::Press);
    frame(&mut app, 436.);
    assert!(
        !app.actions
            .current
            .iter()
            .any(|(_, a)| matches!(a, Action::Attach | Action::Dictate))
    );
    assert_eq!(
        app.editor().unwrap().1.text(),
        "Salut, lume! Acest mesaj ramane local pana la Enter."
    );
    let smaller = frame(&mut app, 372.);
    assert!(smaller.text.contains("Salut, lume!"));
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, Keys::Resized { .. }));
    }
    app.event(smaller.control_at(365., 336.).unwrap(), UiEvent::Press);
    assert!(matches!(io.keys.try_recv(), Ok(Keys::Typed(_))));
    assert!(io.keys.try_recv().is_err());
    assert_eq!(app.editor().unwrap().1.text(), "");
    (io.output)(b"result\r\n\x1b[4;12H\x1b[6n");
    assert_eq!(
        io.keys.try_recv().unwrap(),
        Keys::Typed(b"\x1b[4;12R".to_vec())
    );
    let output = frame(&mut app, 372.);
    assert!(output.text.contains("result"));
    assert!(!output.text.contains("Salut, lume!"));
    app.event(output.control_at(330., 29.).unwrap(), UiEvent::Press);
    let (direct, editor) = app.editor().unwrap();
    assert_eq!(editor.kind, InputKind::Direct);
    assert!(!app.event(draft, UiEvent::Input(Input::Submit)));
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, Keys::Resized { .. }));
    }
    app.apply(Action::Terminal(TermKey::Control));
    app.editor().unwrap().1.insert("c");
    assert!(app.event(direct, UiEvent::Input(Input::Type)));
    assert_eq!(io.keys.try_recv().unwrap(), Keys::Typed(vec![3]));
    app.apply(Action::Terminal(TermKey::Pad));
    let pad = frame(&mut app, 372.);
    capture(&pad, "TerminalPad", 372);
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, Keys::Resized { .. }));
    }
    let left = app
        .actions
        .current
        .iter()
        .find(|(_, a)| *a == Action::Terminal(TermKey::Left))
        .unwrap()
        .0;
    assert!(pad.controls().any(|id| id == left));
    app.event(left, UiEvent::Press);
    assert_eq!(io.keys.try_recv().unwrap(), Keys::Typed(b"\x1b[D".to_vec()));
    (io.output)(done_record);
    frame(&mut app, 372.);
    assert!(app.editor().is_some());
    assert!(!io.keys.is_closed());
    let (draft, editor) = app.editor().unwrap();
    assert_eq!(editor.kind, InputKind::Draft);
    editor.insert("Ω");
    assert!(!app.event(direct, UiEvent::Input(Input::Dismiss)));
    assert!(app.event(draft, UiEvent::Input(Input::Type)));
    let again = frame(&mut app, 372.);
    let glyph_y = |value: &str| {
        again
            .primitives
            .iter()
            .find_map(|p| match p {
                xen::Primitive::Text { y, range, .. } if &again.text[range.clone()] == value => {
                    Some(*y)
                }
                _ => None,
            })
            .unwrap()
    };
    let input_y = glyph_y("Ω");
    assert!((54.0..90.0).contains(&glyph_y("result")));
    assert!((240.0..300.0).contains(&input_y));
    (io.output)(b"\r\nupdated\r\n\x1b[7;3H");
    let updated = frame(&mut app, 372.);
    assert!(updated.primitives.iter().any(|p|matches!(p,xen::Primitive::Text{y,range,..} if &updated.text[range.clone()]=="Ω" && *y==input_y)));
    while let Ok(event) = io.keys.try_recv() {
        assert!(matches!(event, Keys::Resized { .. }));
    }
    assert!(app.event(draft, UiEvent::Input(Input::Submit)));
    assert!(matches!(io.keys.try_recv(), Ok(Keys::Typed(_))));
    assert!(io.keys.try_recv().is_err());
    (io.output)(done_record);
    frame(&mut app, 372.);
    assert_eq!(app.editor().unwrap().1.text(), "");
    (io.output)(b"\r\nABCD\r\n");
    assert!(frame(&mut app, 372.).text.contains("ABCD"));
    (io.output)(&b"line\r\n".repeat(60));
    assert!(!frame(&mut app, 372.).text.contains("ABCD"));
    assert!(app.event(0, UiEvent::Scroll(Scroll::Home)));
    assert!(frame(&mut app, 372.).text.contains("ABCD"));
    assert!(app.event(0, UiEvent::Scroll(Scroll::End)));
    assert!(!frame(&mut app, 372.).text.contains("ABCD"));
    (io.finish)(Ok(Some(0)));
    assert_eq!(app.page, Page::Terminal);
}
#[test]
fn about_scrollbar_tracks_the_grip_and_releases_at_both_ends() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::About);
    app.entered = Some(std::time::Instant::now() - Duration::from_secs(1));
    let mut scene = Scene::default();
    let bounds = Rect::new(0., 0., 390., 680.);
    scene.reset(bounds);
    scene.ui_scale = 1.5;
    app.render(&mut scene, bounds);
    assert!(app.limit > 0.);
    let target = scene.target(382., 63.).unwrap();
    let drag = |phase, point| {
        UiEvent::Drag(xen::Drag::new(
            phase,
            point,
            Rect::new(562.5, 81., 21., 834.),
        ))
    };
    assert!(app.event(target, drag(DragPhase::Start, (573., 94.5))));
    assert!(app.offset < 0.01);
    assert!(app.event(target, drag(DragPhase::Move, (300., 440.))));
    assert!(app.offset > 0. && app.offset < app.limit);
    assert!(app.event(target, drag(DragPhase::End, (300., 1050.))));
    assert_eq!(app.offset, app.limit);
    assert!(app.thumb_drag.is_none());
    scene.reset(bounds);
    scene.ui_scale = 1.5;
    app.render(&mut scene, bounds);
    assert_eq!(
        scene.next_frame(),
        None,
        "the hidden support graphic must be idle"
    );
    let target = scene.target(382., 600.).unwrap();
    assert!(app.event(target, drag(DragPhase::Start, (573., 900.))));
    assert!(app.event(target, drag(DragPhase::End, (573., 0.))));
    assert_eq!(app.offset, 0.);
    assert!(app.event(target, drag(DragPhase::Start, (573., 94.5))));
    assert!(app.event(target, drag(DragPhase::Cancel, (573., 94.5))));
    assert!(app.thumb_drag.is_none());
}
#[test]
fn offscreen_mobile_editor_is_revealed_once_and_keeps_its_selection() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Device);
    app.entered = None;
    app.apply(Action::Edit(Field::Name, "sample".into()));
    frame(&mut app, 810.);
    frame(&mut app, 298.);
    assert!(app.offset > 0.);
    let offset = app.offset;
    for _ in 0..3 {
        frame(&mut app, 298.);
        assert_eq!(app.offset, offset);
        let e = app.editor().unwrap().1;
        assert_eq!(e.selection(), (0, 6));
        assert!(e.reveal_y(Rect::new(0., 54., 390., 174.)).abs() < 0.01);
    }
}
#[test]
fn phone_navigation_search_and_cancel_survive_a_keyboard_resize() {
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    for (i, &page) in app.pages().iter().enumerate() {
        let scene = frame(&mut app, 810.);
        app.event(
            scene.control_at(48. + 97.5 * i as f32, 780.).unwrap(),
            UiEvent::Press,
        );
        assert_eq!(app.page, page);
        let scene = frame(&mut app, 810.);
        assert_eq!(scene.next_frame(), None);
        capture(&scene, &format!("{page:?}"), 810);
    }
    press(&mut app, Action::Nav(Page::Access));
    press(&mut app, Action::Edit(Field::Search, String::new()));
    let (search, editor) = app.editor().unwrap();
    editor.insert("A😀");
    editor.select(5, 0);
    editor.insert("studio");
    assert!(app.event(search, UiEvent::Input(Input::Type)));
    let small = frame(&mut app, 455.);
    assert!(small.text.contains("Studio"));
    assert_eq!(small.text.matches("studio").count(), 1);
    assert!(!small.text.contains("Notebook"));
    assert_eq!(app.editor().unwrap().1.text(), "studio");
    app.event(small.key_target(Key::Back).unwrap(), UiEvent::Press);
    assert!(app.editor().is_none());
    assert!(app.event(0, UiEvent::Swipe { dx: -95. }));
    assert_eq!(app.page, Page::Activity);
}
#[test]
fn new_pairing_challenge_invalidates_old_buttons_and_partial_answers() {
    let b = Arc::new(PhoneFixture::default());
    let mut app = App::new(b.clone(), None).unwrap();
    let id = DeviceId("local".into());
    let peer = Peer::Incoming(id.clone());
    let request = |numbers| DeviceRequest {
        id: id.clone(),
        key: "Synthetic".into(),
        numbers,
        name: None,
        face: None,
    };
    b.requests.lock().unwrap().push(request(vec![1, 2, 3]));
    press(&mut app, Action::Tap(peer.clone(), vec![1, 2, 3], 1));
    let old = app
        .actions
        .current
        .iter()
        .find(|(_, a)| matches!(a, Action::Tap(_, _, 2)))
        .unwrap()
        .0;
    b.requests.lock().unwrap()[0] = request(vec![1, 2, 4]);
    frame(&mut app, 810.);
    app.event(old, UiEvent::Press);
    for n in [4, 4, 2] {
        press(&mut app, Action::Tap(peer.clone(), vec![1, 2, 4], n));
    }
    assert!(b.answers.lock().unwrap().is_empty());
    press(&mut app, Action::Tap(peer, vec![1, 2, 4], 1));
    assert_eq!(*b.answers.lock().unwrap(), vec![(id, Some(vec![4, 2, 1]))]);
}

/// The phone screenshots of the Play listing, from the real interface over the fixture: no person's data can appear.
/// `ATHENA_STORE_SHOTS=<folder> cargo test -p athena-ui store_screenshots -- --ignored` writes 1080x1920 PNGs.
#[test]
#[ignore = "writes the Play screenshots on request"]
fn store_screenshots() {
    let folder = std::path::PathBuf::from(
        std::env::var_os("ATHENA_STORE_SHOTS").expect("ATHENA_STORE_SHOTS"),
    );
    std::fs::create_dir_all(&folder).unwrap();
    let fixture = PhoneFixture {
        sample_app: true,
        store: true,
        ..Default::default()
    };
    let app = App::new(Arc::new(fixture), None).unwrap();
    let (width, height) = (1080, 1920);
    let mut window = xen::Headless::new(app, width, height).with_scale(2.75);
    for (n, page) in [Page::Connect, Page::Access, Page::Activity, Page::Device]
        .into_iter()
        .enumerate()
    {
        window.app_mut().go(page);
        window.frame();
        window.advance(Duration::from_secs(5));
        window.frame();
        let rgb: Vec<u8> = window
            .pixels()
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        let file = std::fs::File::create(folder.join(format!("phone-{}.png", n + 1))).unwrap();
        let mut png = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        png.set_color(png::ColorType::Rgb);
        png.write_header().unwrap().write_image_data(&rgb).unwrap();
    }
}

#[test]
fn holding_a_card_lifts_it_and_dragging_reorders_the_page_live() {
    use xen::{Headless, TouchPhase};
    let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
    app.go(Page::Device);
    let mut window = Headless::new(app, 390, 4000);
    window.frame();
    let spans = window.app().card_spans.borrow().clone();
    assert!(spans.len() >= 2);
    let (first, top, bottom) = spans[0];
    let (second, _, below) = spans[1];
    let middle = (top + bottom) / 2.;
    // A press that travels is a scroll, not a hold: nothing lifts.
    window.touch(1, TouchPhase::Start, 195., middle);
    window.touch(1, TouchPhase::Move, 195., middle + 40.);
    window.advance(Duration::from_secs(1));
    window.frame();
    window.touch(1, TouchPhase::End, 195., middle + 40.);
    assert_eq!(window.app().lifted, None);
    assert!(!window.app().arranging);
    window.app_mut().offset = 0.;
    window.frame();
    // A press that rests lifts the card, and it passes its neighbour once past that one's middle.
    window.touch(2, TouchPhase::Start, 195., middle);
    window.advance(Duration::from_secs(1));
    window.frame();
    assert_eq!(window.app().lifted, Some(first));
    assert!(window.app().arranging);
    window.touch(2, TouchPhase::Move, 195., middle + 60.);
    window.frame();
    if let Some(dir) = std::env::var_os("XEN_TEST_FRAMES") {
        let rgb: Vec<u8> = window.pixels()[..390 * 900]
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        image::save_buffer(
            std::path::Path::new(&dir).join("arrange-lifted.png"),
            &rgb,
            390,
            900,
            image::ColorType::Rgb8,
        )
        .unwrap();
    }
    window.touch(2, TouchPhase::Move, 195., below - 2.);
    window.frame();
    let page = window.app().layout.page_of(first);
    let order: Vec<CardId> = window
        .app()
        .layout
        .cards(page)
        .iter()
        .copied()
        .filter(|card| [first, second].contains(card))
        .collect();
    assert_eq!(order, [second, first]);
    window.touch(2, TouchPhase::End, 195., below - 2.);
    assert_eq!(window.app().lifted, None);
    assert!(window.app().arranging);
    press(window.app_mut(), Action::DoneArranging);
    assert!(!window.app().arranging);
}

#[test]
fn a_carried_card_passes_a_neighbour_only_past_its_half() {
    use super::actions::step;
    let heights = [100., 300., 50.];
    assert_eq!(step(0, 149., &heights), None);
    assert_eq!(step(0, 151., &heights), Some((1, 300.)));
    assert_eq!(step(1, -51., &heights), Some((0, -100.)));
    assert_eq!(step(1, 24., &heights), None);
    assert_eq!(step(2, 400., &heights), None);
    assert_eq!(step(0, -400., &heights), None);
}
