//! What the desktop itself tells the person while no window of Athena is in front: that a device asks to pair with this
//! computer, and once that there is a newer Athena. Pressing it brings the window where that is answered.
//!
//! The session's bus is only connected to while something is said there.
use crate::Window;
use athena_api::sentence;
use athena_ui::{
    UpdateStage,
    desktop::{Called, DesktopBackend, Matter},
    native::{DESKTOP_ID, Handover},
};
use athena_view::announce::{Note, Place, Step, asked};
use futures_lite::StreamExt;
use std::{
    collections::HashMap,
    future::Future,
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use zbus::Variant;

/// Whether the person wants to be told, unless they said otherwise.
const SETTING: &str = "ui.announce";
/// Which newer Athena they were told of.
const TOLD: &str = "updates.told";
/// How long a window that is open has to answer before another one is opened.
const SOON: Duration = Duration::from_secs(1);
/// How long one that is opened has.
const OPENS: Duration = Duration::from_secs(30);
/// How long whoever shows notifications has to answer.
const ANSWERS: Duration = Duration::from_secs(10);

/// There is a newer Athena, unless it is about to take the place of this one by itself.
fn newer(window: &Window) -> Option<Note> {
    let updates = window.updates()?;
    let alone = updates.alone == Some(true);
    if alone && matches!(&updates.stage, UpdateStage::There { by_hand: None, .. }) {
        return None;
    }
    let (_, title) = updates.stage.news()?;
    Some(Note {
        of: vec![title.to_string()],
        title,
        text: sentence!("Open Athena to see what is new."),
    })
}

/// What came of what was said.
enum Heard {
    /// This lets a window come to the front for the notification with this number.
    Leave(u32, String),
    Pressed(u32),
    /// It is not there any more.
    Gone(u32),
    Other,
}

/// Whoever shows the desktop's notifications.
struct Desktop {
    place: zbus::Proxy<'static>,
    signals: zbus::proxy::SignalStream<'static>,
}

impl Desktop {
    async fn open() -> zbus::Result<Self> {
        let session = zbus::connection::Builder::session();
        let session = session.method_timeout(ANSWERS).build().await?;
        let (name, path) = (
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
        );
        let place = zbus::Proxy::new_owned(session, name, path, name).await?;
        // Before anything is said, so that no answer is missed.
        let signals = place.receive_all_signals().await?;
        Ok(Self { place, signals })
    }

    /// Says it in the place of the one with this number, if one is there: its title, its text, and what pressing it does.
    /// Returns the number it has.
    async fn say(&self, instead: Option<u32>, said: &[impl AsRef<str>; 3]) -> zbus::Result<u32> {
        let [title, text, open] = said.each_ref().map(AsRef::as_ref);
        let hints = HashMap::from([("desktop-entry", Variant::from(DESKTOP_ID))]);
        let note = (
            "Athena",
            instead.unwrap_or_default(),
            DESKTOP_ID,
            title,
            text,
            vec!["default", open],
            hints,
            -1i32,
        );
        self.place.call("Notify", &note).await
    }

    async fn close(&self, number: u32) {
        // One that is gone already is no matter.
        let _: zbus::Result<()> = self.place.call("CloseNotification", &number).await;
    }

    async fn hear(&mut self) -> Option<Heard> {
        let signal = self.signals.next().await?;
        let body = signal.body();
        let heard = match signal.header().member().map(|name| name.as_str()) {
            Some("ActivationToken") => body
                .deserialize()
                .map(|(id, leave)| Heard::Leave(id, leave)),
            Some("ActionInvoked") => body
                .deserialize()
                .map(|(id, _): (_, String)| Heard::Pressed(id)),
            Some("NotificationClosed") => {
                body.deserialize().map(|(id, _): (_, u32)| Heard::Gone(id))
            }
            _ => Ok(Heard::Other),
        };
        Some(heard.unwrap_or(Heard::Other))
    }
}

/// Opens a window, which takes what it is called for once it follows this service.
fn open(program: &Path, leave: Option<&str>) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new(program);
    // It stays when this service goes.
    command.process_group(0).stdin(Stdio::null());
    if let Some(leave) = leave.and_then(Handover::from_text) {
        leave.give_to(&mut command);
    }
    let mut window = incidents::as_before(|| command.spawn())?;
    std::thread::Builder::new()
        .name("athena-window".to_owned())
        .spawn(move || window.wait())?;
    Ok(())
}

/// Brings a window: one that is open, or a new one of `program`.
async fn bring(window: Arc<Window>, program: PathBuf, mut called: Called) {
    let windows = window.windows();
    if windows.any() && windows.call(called.clone(), SOON).await {
        return;
    }
    // A new one is given its leave as it is started.
    match open(&program, called.leave.take().as_deref()) {
        Ok(()) => {
            windows.call(called, OPENS).await;
        }
        Err(why) => eprintln!("athena-daemon: no window: {why}"),
    }
}

/// Tells the person until `over` is ready, and has `program` run for a window where none is open.
pub async fn follow(window: Arc<Window>, program: PathBuf, over: impl Future<Output = ()>) {
    let settings = window.desk().settings();
    let (mut changes, mut front) = (window.desk().changes(), window.windows().front());
    let mut places = [
        (Matter::Pairing, Place::passing()),
        (Matter::Update, Place::news(settings.get(TOLD))),
    ];
    let mut desktop: Option<Desktop> = None;
    let mut leave = None;
    tokio::pin!(over);
    loop {
        changes.mark_unchanged();
        let seen = *front.borrow_and_update() != 0 || !settings.flag(SETTING, true);
        let mut waits = None;
        for (matter, place) in &mut places {
            let note = match matter {
                Matter::Pairing => window.permissions().ok().and_then(asked),
                Matter::Update => newer(&window),
            };
            let now = Instant::now();
            match (place.step(note.as_ref(), seen, now), note) {
                (Step::Say, Some(note)) => {
                    let said = say(&mut desktop, place.shown, &note, &window).await;
                    if let Err(why) = &said {
                        eprintln!("athena-daemon: the desktop was not told: {why}");
                    }
                    place.said(note, said.ok(), now);
                }
                (Step::Wait(until), _) => waits = Some(waits.map_or(until, |one| until.min(one))),
                (Step::Close, _) => {
                    if let (Some(desktop), Some(number)) = (&desktop, place.shown.take()) {
                        desktop.close(number).await;
                    }
                }
                _ => {}
            }
        }
        if let [told] = places[1].1.told.as_slice()
            && settings.get(TOLD).as_ref() != Some(told)
            && let Err(why) = settings.set(TOLD, told)
        {
            eprintln!("athena-daemon: {why}");
        }
        if places.iter().all(|(_, place)| place.shown.is_none()) {
            desktop = None;
        }
        tokio::select! {
            () = &mut over => break,
            changed = changes.changed() => if changed.is_err() { break },
            _ = front.changed() => {}
            () = tokio::time::sleep_until(waits.unwrap_or_else(Instant::now).into()), if waits.is_some() => {}
            heard = async { desktop.as_mut()?.hear().await }, if desktop.is_some() => match heard {
                Some(Heard::Leave(number, given)) => leave = Some((number, given)),
                Some(Heard::Pressed(number)) => {
                    let of = |(_, place): &&(_, Place)| place.shown == Some(number);
                    if let Some((matter, _)) = places.iter().find(of) {
                        let leave = leave.take().filter(|(of, _)| *of == number);
                        let called = Called { matter: *matter, leave: leave.map(|(_, leave)| leave) };
                        tokio::spawn(bring(window.clone(), program.clone(), called));
                    }
                }
                Some(Heard::Gone(number)) => {
                    for (_, place) in &mut places {
                        place.shown = place.shown.filter(|shown| *shown != number);
                    }
                }
                Some(Heard::Other) => {}
                // The bus ended.
                None => places.iter_mut().for_each(|(_, place)| place.shown = None),
            },
        }
    }
    if let Some(desktop) = &desktop {
        for number in places.iter().filter_map(|(_, place)| place.shown) {
            desktop.close(number).await;
        }
    }
}

async fn say(
    desktop: &mut Option<Desktop>,
    instead: Option<u32>,
    note: &Note,
    window: &Window,
) -> zbus::Result<u32> {
    let desktop = match desktop {
        Some(desktop) => desktop,
        None => desktop.insert(Desktop::open().await?),
    };
    let (words, open) = (window.words(), sentence!("Open Athena"));
    let said = [&note.title, &note.text, &open].map(|one| one.said_in(words));
    desktop.say(instead, &said).await
}
