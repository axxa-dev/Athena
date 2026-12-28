//! A page of an extension that is open: the process that is behind it, and the thread that speaks with it.
//!
//! The process hears of one thing at a time. Until it is done with it, it is owed whatever it asks for; what the person does
//! in the meantime waits. Letting go of the [`Open`] page ends all of it, also a program that runs on the device for it.
//!
//! What it may do is looked up for every command, so what is given or taken back meanwhile holds from the next one on. A
//! command that the person wants to be asked about waits here until they answer, and so does the first one that a button
//! leads to by which something is lost.
use super::{Deed, End, Extensions, Installed};
use crate::program::{self, Ran};
use athena_api::{Sentence, Words, sentence};
use athena_plugin_api::{
    Answer, Ask, Call, Denied, Kind, Screen,
    manifest::{Grant, Wish},
    screen::{Does, Look, Part, Shown},
    wire::{self, Limits, Message, Stopped},
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// The most that waits for a page which is not done yet.
const MOST_WAITING: usize = 16;
/// How long a question stands before it can be answered with yes. A press that was meant for what stood there before, or
/// the second of two quick ones, agrees to nothing.
pub const READING: Duration = Duration::from_millis(500);

/// What a page needs from whoever shows it.
pub trait Hands: Send + Sync + 'static {
    /// Starts the process an extension runs in.
    fn start(&self) -> io::Result<Process>;
    /// Runs a program on a device, or with `None` on this one, until it ends or `stop` is told.
    fn run(&self, device: Option<&str>, words: Vec<String>, stop: Stop) -> Result<Ran, Sentence>;
    /// What everything is written in now.
    fn words(&self) -> Words;
    /// Something of a page is different.
    fn changed(&self);
}

/// The process behind a page.
pub struct Process {
    pub from: Box<dyn Read + Send>,
    pub to: Box<dyn Write + Send>,
    /// Ends it, whatever it is doing. It may have ended already.
    pub end: Box<dyn Fn() + Send + Sync>,
}

/// Told when a page is closed.
#[derive(Clone)]
pub struct Stop(watch::Receiver<bool>);

impl Stop {
    pub async fn stopped(mut self) {
        // The page is gone when nobody can tell any more.
        let _ = self.0.wait_for(|stopped| *stopped).await;
    }
}

/// What a page is opened for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct On {
    /// `None` is the device this runs on.
    pub key: Option<String>,
    pub kind: Kind,
    /// What the person calls it. Of the device this runs on nothing is said.
    pub name: String,
}

/// A page that is open. It ends with this.
pub struct Open {
    shared: Arc<Shared>,
    stop: watch::Sender<bool>,
}

struct Shared {
    extensions: Arc<Extensions>,
    hands: Arc<dyn Hands>,
    installed: Arc<Installed>,
    on: Option<On>,
    stop: Stop,
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    /// Each with whether something is lost by it.
    waiting: VecDeque<(Call, bool)>,
    /// What it hears now is such a one, and nobody was asked yet.
    careful: bool,
    question: Option<Asked>,
    shown: Option<Arc<Shown>>,
    /// Since when it is doing something.
    busy: Option<Instant>,
    ended: Option<Sentence>,
    closed: bool,
    end: Option<Box<dyn Fn() + Send + Sync>>,
}

/// A question the person did not answer yet, or did just now.
struct Asked {
    question: Question,
    since: Instant,
    answer: Option<bool>,
}

/// Something an extension is about to do, which the person is asked about. It is said by Athena, out of what will be run.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Question {
    /// The command, as one would write it for a shell. There is no shell.
    pub command: String,
    /// The right it needs, by its id.
    pub right: String,
}

/// How it stands with a page.
#[derive(Clone, Debug)]
pub struct Now {
    pub shown: Option<Arc<Shown>>,
    /// What it waits for the person to answer.
    pub question: Option<Question>,
    pub busy: Option<Instant>,
    /// Why it is over.
    pub ended: Option<Sentence>,
}

impl Open {
    /// Opens the page `page` of an extension.
    pub fn start(
        extensions: Arc<Extensions>,
        hands: Arc<dyn Hands>,
        installed: Arc<Installed>,
        page: &str,
        on: Option<On>,
    ) -> Self {
        let (stop, stopped) = watch::channel(false);
        let first = Call::Open {
            page: page.to_owned(),
            device: on.as_ref().map(|on| on.kind),
            language: hands.words().language().tag().to_owned(),
        };
        let state = State {
            waiting: [(first, false)].into(),
            busy: Some(Instant::now()),
            ..State::default()
        };
        let shared = Arc::new(Shared {
            extensions,
            hands,
            installed,
            on,
            stop: Stop(stopped),
            state: Mutex::new(state),
            wake: Condvar::new(),
        });
        let thread = std::thread::Builder::new().name("extension".into()).spawn({
            let shared = shared.clone();
            move || shared.serve()
        });
        if let Err(error) = thread {
            shared.end(sentence!(
                "It could not be started: {reason}",
                reason = error
            ));
        }
        Self { shared, stop }
    }

    pub fn now(&self) -> Now {
        let state = self.shared.state();
        Now {
            shown: state.shown.clone(),
            question: state
                .question
                .as_ref()
                .filter(|asked| asked.answer.is_none())
                .map(|asked| asked.question.clone()),
            busy: state.busy,
            ended: state.ended.clone(),
        }
    }

    /// The person did something on the page.
    pub fn tell(&self, call: Call) {
        let mut state = self.shared.state();
        if state.ended.is_some() {
            return;
        }
        // Of what is written or chosen anew while it waits only the last is of use, and one press is one press.
        let same = |other: &Call| match (&call, other) {
            (Call::Written { id, .. }, Call::Written { id: other, .. })
            | (Call::Chosen { id, .. }, Call::Chosen { id: other, .. })
            | (Call::Turned { id, .. }, Call::Turned { id: other, .. }) => id == other,
            _ => call == *other,
        };
        if state.waiting.back().is_some_and(|(call, _)| same(call)) {
            state.waiting.pop_back();
        }
        if state.waiting.len() < MOST_WAITING {
            let careful = match (&call, &state.shown) {
                (Call::Pressed(what), Some(shown)) => loses(shown, what),
                _ => false,
            };
            state.waiting.push_back((call, careful));
        }
        state.busy.get_or_insert_with(Instant::now);
        drop(state);
        self.shared.wake.notify_one();
    }

    /// The person answers what they are asked. A yes that comes sooner than anybody reads is none.
    pub fn answer(&self, yes: bool) {
        let mut state = self.shared.state();
        if let Some(asked) = &mut state.question
            && asked.answer.is_none()
            && (!yes || asked.since.elapsed() >= READING)
        {
            asked.answer = Some(yes);
            drop(state);
            self.shared.wake.notify_one();
        }
    }
}

/// Whether a button that tells this is one by which something is lost.
fn loses(shown: &Shown, what: &str) -> bool {
    shown.screen.parts.iter().any(|part| match part {
        Part::Buttons(buttons) => buttons.iter().any(|button| {
            button.look == Look::Danger
                && matches!(&button.does, Does::Tell(tells) if tells == what)
        }),
        _ => false,
    })
}

impl Drop for Open {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        state.closed = true;
        let end = state.end.take();
        drop(state);
        self.stop.send_replace(true);
        self.shared.wake.notify_one();
        if let Some(end) = end {
            end();
        }
    }
}

/// Why there is nothing more to say to the process.
enum Over {
    /// The page is closed.
    Closed,
    /// This is why, for the person.
    Ended(Sentence),
}

impl From<io::Error> for Over {
    fn from(error: io::Error) -> Self {
        Self::Ended(sentence!("It ended by itself: {reason}", reason = error))
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn end(&self, why: Sentence) {
        let mut state = self.state();
        if state.closed {
            return;
        }
        (state.ended, state.busy) = (Some(why), None);
        state.waiting.clear();
        drop(state);
        self.hands.changed();
    }

    fn serve(&self) {
        let Err(over) = self.run();
        // It may be alive still, when what it says cannot be understood.
        let end = self.state().end.take();
        if let Some(end) = end {
            end();
        }
        if let Over::Ended(why) = over {
            self.end(why);
        }
    }

    fn run(&self) -> Result<std::convert::Infallible, Over> {
        let failed = |error: io::Error| {
            Over::Ended(sentence!(
                "It could not be started: {reason}",
                reason = error
            ))
        };
        let file = std::fs::read(self.extensions.file(self.installed.id())).map_err(failed)?;
        // What was allowed something is this file, and no other.
        if super::digest(&file) != self.installed.digest {
            return Err(Over::Ended(sentence!(
                "Its file is another one now. Open the page again."
            )));
        }
        let Process {
            mut from,
            mut to,
            end,
        } = self.hands.start().map_err(failed)?;
        {
            let mut state = self.state();
            if state.closed {
                drop(state);
                end();
                return Err(Over::Closed);
            }
            state.end = Some(end);
        }
        let limits = serde_json::to_vec(&Limits::default()).map_err(io::Error::from)?;
        wire::send(&mut to, wire::LOAD, &limits, &file)?;
        drop(file);
        loop {
            self.answer_until_done(&mut *from, &mut *to)?;
            let call = self.next()?;
            wire::send(
                &mut to,
                wire::CALL,
                &serde_json::to_vec(&call).map_err(io::Error::from)?,
                &[],
            )?;
        }
    }

    /// Waits for something to tell it.
    fn next(&self) -> Result<Call, Over> {
        let mut state = self.state();
        loop {
            if state.closed {
                return Err(Over::Closed);
            }
            if let Some((call, careful)) = state.waiting.pop_front() {
                state.careful = careful;
                return Ok(call);
            }
            if state.busy.take().is_some() {
                drop(state);
                self.hands.changed();
                state = self.state();
                continue;
            }
            state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn answer_until_done(&self, from: &mut dyn Read, to: &mut dyn Write) -> Result<(), Over> {
        loop {
            let Some(message) = wire::receive(&mut &mut *from)? else {
                return Err(Over::Ended(sentence!("It ended by itself.")));
            };
            match message.kind {
                wire::DONE => return Ok(()),
                wire::ASK => {
                    let (answer, bytes) = self.answer(&message);
                    let answer = serde_json::to_vec(&answer).map_err(io::Error::from)?;
                    wire::send(&mut &mut *to, wire::ANSWER, &answer, &bytes)?;
                }
                wire::SHOW => self.show(message)?,
                wire::STOPPED => {
                    let why: Stopped =
                        serde_json::from_slice(&message.text).map_err(io::Error::from)?;
                    return Err(Over::Ended(why.into()));
                }
                _ => return Err(io::Error::from(io::ErrorKind::InvalidData).into()),
            }
        }
    }

    fn show(&self, message: Message) -> Result<(), Over> {
        let wrong = |why: String| Over::Ended(Stopped::Failed(why).into());
        let mut screen: Screen =
            serde_json::from_slice(&message.text).map_err(|error| wrong(error.to_string()))?;
        screen.bytes = message.bytes;
        self.state().shown = Some(Arc::new(Shown::new(screen).map_err(wrong)?));
        self.hands.changed();
        Ok(())
    }

    fn answer(&self, message: &Message) -> (Answer, Vec<u8>) {
        let id = self.installed.id();
        let failed = |why: Sentence| Denied::Failed(why.said_in(self.hands.words()).into_owned());
        let denied = match serde_json::from_slice(&message.text) {
            Ok(Ask::Run { program, arguments }) => match self.program(program, arguments) {
                Ok(Ok(Ran {
                    code,
                    output,
                    error,
                    cut,
                })) => return (Answer::Ran { code, error, cut }, output),
                Ok(Err(why)) => failed(why),
                Err(denied) => denied,
            },
            Ok(Ask::Read { name }) => {
                let kept = self.extensions.read_kept(id, &name);
                return (Answer::Read(kept.is_some()), kept.unwrap_or_default());
            }
            Ok(Ask::Write { name }) => {
                match self.extensions.write_kept(id, &name, &message.bytes) {
                    Ok(()) => return (Answer::Written, Vec::new()),
                    Err(why) => failed(why),
                }
            }
            // One that knows more than this Athena does without it.
            Err(_) => Denied::Unknown,
        };
        (Answer::Denied(denied), Vec::new())
    }

    fn program(
        &self,
        program: String,
        arguments: Vec<String>,
    ) -> Result<Result<Ran, Sentence>, Denied> {
        let rights = &self.installed.extension.manifest.rights;
        let on = self.on.as_ref();
        let covers = |wish: &&Wish| {
            on.is_some_and(|on| wish.is_for(on.kind)) && wish.right.covers(&program, &arguments)
        };
        // Several may be for it: the one that was given most freely counts.
        let grant = |wish: &&Wish| self.grant(&wish.id);
        let Some((wish, on)) = rights.iter().filter(covers).max_by_key(grant).zip(on) else {
            return Err(Denied::Unasked);
        };
        let Some(grant) = self.grant(&wish.id) else {
            return Err(Denied::Right(wish.id.clone()));
        };
        let words = [vec![program], arguments].concat();
        let command = match program::quoted(&words) {
            Ok(command) => seen(&command),
            Err(why) => return Ok(Err(why)),
        };
        let careful = std::mem::take(&mut self.state().careful);
        let deed = |end| Deed {
            at: 0,
            extension: self.installed.id().to_owned(),
            name: self.installed.extension.manifest.name.clone(),
            device: on.key.clone(),
            on: on.name.clone(),
            command: command.clone(),
            end,
        };
        // A question stands for as long as nobody answers it. What was taken back meanwhile is not given again by a yes.
        let agreed = || self.agreed(&command, &wish.id) && self.grant(&wish.id).is_some();
        if (careful || grant == Grant::Ask) && !agreed() {
            self.note(deed(End::Refused));
            return Err(Denied::Right(wish.id.clone()));
        }
        let ran = self.hands.run(on.key.as_deref(), words, self.stop.clone());
        self.note(deed(match &ran {
            Ok(ran) => End::Ran(ran.code),
            Err(_) => End::Failed,
        }));
        Ok(ran)
    }

    /// How the person gives a right now, to this very file and for the device of the page.
    fn grant(&self, right: &str) -> Option<Grant> {
        let list = self.extensions.list();
        let same = |one: &&Arc<Installed>| one.digest == self.installed.digest;
        let now = list.find(self.installed.id()).filter(same)?;
        now.grant(self.on.as_ref()?.key.as_deref(), right)
    }

    /// Asks the person, and waits. A page that is closed answers no.
    fn agreed(&self, command: &str, right: &str) -> bool {
        let mut state = self.state();
        state.question = Some(Asked {
            question: Question {
                command: command.to_owned(),
                right: right.to_owned(),
            },
            since: Instant::now(),
            answer: None,
        });
        drop(state);
        self.hands.changed();
        let mut state = self.state();
        let yes = loop {
            if state.closed {
                break false;
            }
            if let Some(yes) = state.question.as_ref().and_then(|asked| asked.answer) {
                break yes;
            }
            state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
        };
        state.question = None;
        // It begins only now to do what it was held up for.
        state.busy = Some(Instant::now());
        drop(state);
        self.hands.changed();
        yes
    }

    fn note(&self, deed: Deed) {
        if let Err(error) = self.extensions.deeds.add(deed) {
            tracing::warn!("what an extension did was not written down: {error}");
        }
    }
}

/// A command as a person reads it: on one line, and with nothing in it that hides or turns around what stands beside it.
fn seen(command: &str) -> String {
    let hides = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    command
        .chars()
        .map(|c| if hides(c) { '\u{fffd}' } else { c })
        .collect()
}
