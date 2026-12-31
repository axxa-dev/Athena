//! Athena on a computer, for a window: the phones it knows and whether each is open for `adb`, the commands run on
//! them (the terminal), and what happened (the console). Every call returns at once; the work runs on the runtime it was
//! given, and [`Desk::changes`] wakes whoever shows it when anything changed.
#[cfg(all(feature = "desktop", unix))]
use crate::service_link::{Links, Refusal, Stream, Wanted};
#[cfg(feature = "desktop")]
use crate::{adb, picture};
use crate::{
    network::Choices,
    phones::{Phone, Phones},
    profile::Profile,
    program::{self, Ran},
    session::{self, Opened, Step},
    settings::Settings,
};
use athena_api::{Said, Sentence, sentence};
use athena_core::PeerKey;
use athena_net::{
    Endpoint, SecretKey, bind, card_change,
    control::{self, ControlError},
    discovery::{Found, Looking},
    identity, pair, peer_key,
    permissions::{OwnChange, now},
    presence::{self, PresenceError},
    tunnel::Direct,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::{
    runtime::Handle,
    sync::{oneshot, watch},
    task::JoinHandle,
};

/// Lines the console keeps.
pub const CONSOLE_LINES: usize = 2000;
/// Lines of a phone's log kept apart from the console, so a busy log never pushes Athena's own events out.
pub const LOG_LINES: usize = 5000;
/// Commands the terminal keeps for each device.
pub const RUNS: usize = 60;
/// What one command may print before the rest is let go.
pub const RUN_OUTPUT: usize = 512 * 1024;
/// How long one command may run.
pub const RUN_TIME: Duration = Duration::from_secs(120);

/// Whether a phone is open for `adb`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    Off,
    /// Asking the phone, opening the port or connecting `adb`: the sentence says which.
    Opening(Sentence),
    /// Open: `adb -s <serial>` reaches it.
    Open {
        serial: String,
        since: u64,
    },
    Failed(Sentence),
}

/// Where a pairing with a phone is, for the person beside the two devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingState {
    /// The phone is being reached and the code made.
    Asking,
    /// Both screens show these five numbers, this one in this order: the person taps them in an order they choose, here and
    /// on the phone.
    Choose { numbers: Vec<u8> },
    /// This person tapped their sequence here; the phone's is still to come.
    Answered,
}

/// Whether a paired device is there, as it says on the connection this device keeps to it (see `athena_net::presence`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// There and awake.
    Online,
    /// There, and it says it sleeps: a phone's screen is off, a computer suspends or its lid is closed.
    Sleeping,
    /// Not reached: its host is off, it is away from every network, or it does not let this device see it.
    Offline,
}

/// The first wait before a device that went away is looked for again, and the longest.
const FOLLOW_FIRST: Duration = Duration::from_secs(3);
/// The longest a device that does not answer is left before it is asked again. Each asking is a handshake tried for
/// most of half a minute, through a relay when there is one: every minute, it was most of what an idle device heard.
const FOLLOW_LAST: Duration = Duration::from_secs(300);

/// How long a phone that sleeps is kept open here with nothing carried to it. An open connection wakes both ends every few
/// seconds only to say that it is there.
const PHONE_UNUSED: Duration = Duration::from_secs(300);

/// The first wait before a phone that could not be opened is tried again by itself, and the longest.
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_LAST: Duration = Duration::from_secs(300);

/// How long a phone that could not be opened `failures` times in a row waits before the desk tries it again by itself: twice
/// as long each time, up to [`RETRY_LAST`]. A phone whose ADB is off stays there and announced for hours; asked every few
/// seconds, each asking wakes both devices and their radios for nothing. A press on Connect does not wait, and neither does
/// a phone that went away and came back.
fn retry_wait(failures: u32) -> Duration {
    let times = 1u32
        .checked_shl(failures.saturating_sub(1))
        .unwrap_or(u32::MAX);
    RETRY_FIRST.saturating_mul(times).min(RETRY_LAST)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneView {
    pub phone: Phone,
    pub state: LinkState,
    /// A pairing in progress with it.
    pub pairing: Option<PairingState>,
    /// Whether it is there, for a paired device once it was looked for; `None` before that, and for one not paired.
    pub presence: Option<Presence>,
    /// It is announced on this network now: where a device not paired yet is shown among the ones found here.
    pub here: bool,
}

/// How a console line reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Warn,
    Bad,
    /// A line of the phone's own log.
    Log,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLine {
    pub at: u64,
    pub tone: Tone,
    pub text: Said,
}

/// A command run in the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunView {
    pub id: u64,
    /// The phone it ran on, by name.
    pub phone: String,
    pub line: String,
    /// What it printed, or why it did not run.
    pub output: Said,
    pub running: bool,
    pub code: Option<i32>,
    pub cut: bool,
    pub at: u64,
}

struct Link {
    state: LinkState,
    task: Option<JoinHandle<()>>,
    opened: Option<Opened>,
    /// How many times in a row it could not be opened, and when the desk tries it again by itself (see [`retry_wait`]).
    failures: u32,
    retry_at: Option<Instant>,
}

impl Link {
    /// Not waiting any more: it opened, its person chose, or it came back.
    fn forget_failures(&mut self) {
        self.failures = 0;
        self.retry_at = None;
    }
}

struct Pairing {
    state: PairingState,
    /// Where the sequence this person taps goes, once the numbers are shown; taken when they answer.
    answer: Option<oneshot::Sender<Option<Vec<u8>>>>,
    task: JoinHandle<()>,
}

struct Run {
    view: RunView,
    /// The device it ran on.
    key: String,
    stop: Option<oneshot::Sender<()>>,
}

struct Logcat {
    key: String,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct State {
    links: HashMap<String, Link>,
    pairings: HashMap<String, Pairing>,
    console: VecDeque<ConsoleLine>,
    /// The followed phone's log, oldest first; its tone is the line's priority (see [`log_tone`]).
    log: VecDeque<ConsoleLine>,
    runs: VecDeque<Run>,
    next_run: u64,
    target: Option<String>,
    logcat: Option<Logcat>,
    /// The paired devices followed, each by a task that keeps a connection to it (see [`Desk::follow_paired`]).
    followers: HashMap<String, JoinHandle<()>>,
    presence: HashMap<String, Presence>,
    /// The phones that slept when last heard, each watched by one [`let_sleep`].
    asleep: HashSet<String>,
}

struct Inner {
    home: PathBuf,
    runtime: Handle,
    key: Mutex<SecretKey>,
    phones: Phones,
    /// This device's settings; on a phone, the ones its owner keeps (two copies of one file would write over each other).
    settings: Arc<Settings>,
    /// Bound at the first connection, and closed when the identity is replaced.
    endpoint: tokio::sync::Mutex<Option<Endpoint>>,
    /// The endpoint of this device's own host while it runs, which connections then go out from (see
    /// [`Desk::share_endpoint`]).
    shared: Mutex<Option<SharedEndpoint>>,
    state: Mutex<State>,
    /// The connections lent to programs that run beside the service.
    #[cfg(all(feature = "desktop", unix))]
    services: Links,
    changed: watch::Sender<u64>,
    /// Discovery and pairing changes only, not UI refreshes or terminal output.
    reconnect: watch::Sender<()>,
    /// The devices announced on this network changed.
    announced: watch::Sender<()>,
    /// The name this device is shown by until its person names it, when it is not this computer's own (a phone's model).
    default_name: Option<String>,
    /// Listening on the network for devices that announce themselves, from the first time the list is asked for; the
    /// error when the network refused it, which is not asked again.
    looking: Mutex<Option<Result<Looking, Sentence>>>,
    /// Whether this device sleeps, when something tells (a phone's screen): while it does, nobody looks at the list
    /// and no paired device is followed (see [`Desk::follow_while_awake`]).
    sleeping: Mutex<Option<watch::Receiver<bool>>>,
}

/// Gives the endpoint of this device's host while it runs.
type SharedEndpoint = Arc<dyn Fn() -> Option<Endpoint> + Send + Sync>;

#[derive(Clone)]
pub struct Desk {
    inner: Arc<Inner>,
}

impl Desk {
    /// The desk kept in `home`, doing its work on `runtime`. Opens no socket until a phone is connected.
    pub fn open(home: &Path, runtime: Handle) -> Result<Desk, Sentence> {
        Desk::open_sharing(home, runtime, Arc::new(Settings::open(home)?), None)
    }

    /// [`Desk::open`] with the `settings` another part of this process already keeps for `home` (a phone's owner), and the
    /// name the device is shown by until its person names it, when that is not the computer's own.
    pub fn open_sharing(
        home: &Path,
        runtime: Handle,
        settings: Arc<Settings>,
        default_name: Option<String>,
    ) -> Result<Desk, Sentence> {
        let key = identity::load(home).map_err(Sentence::quoted)?;
        let (changed, _) = watch::channel(0);
        Ok(Desk {
            inner: Arc::new(Inner {
                home: home.to_owned(),
                runtime,
                key: Mutex::new(key),
                phones: Phones::new(home),
                settings,
                endpoint: tokio::sync::Mutex::new(None),
                shared: Mutex::new(None),
                state: Mutex::new(State::default()),
                #[cfg(all(feature = "desktop", unix))]
                services: Links::default(),
                changed,
                reconnect: watch::channel(()).0,
                announced: watch::channel(()).0,
                default_name,
                looking: Mutex::new(None),
                sleeping: Mutex::new(None),
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn bump(&self) {
        self.inner.changed.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Tell whoever shows the desk to read it again: something it shows changed outside it (the desktop's theme).
    pub fn wake(&self) {
        self.bump();
    }

    pub fn changes(&self) -> watch::Receiver<u64> {
        self.inner.changed.subscribe()
    }

    pub fn home(&self) -> &Path {
        &self.inner.home
    }

    pub fn settings(&self) -> &Settings {
        &self.inner.settings
    }

    /// The settings, for another part of this process that keeps state in the same folder.
    pub fn shared_settings(&self) -> Arc<Settings> {
        self.inner.settings.clone()
    }

    /// This computer's key, which a phone's person compares with the one on the phone.
    pub fn identity(&self) -> String {
        peer_key(self.key().public()).to_string()
    }

    fn key(&self) -> SecretKey {
        self.inner
            .key
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Make this computer a new one, because its person asked: a new key, every phone closed. Each phone must allow it
    /// again; the old key is kept once beside the new one.
    pub fn reset_identity(&self) -> Result<(), Sentence> {
        let key = identity::reset(&self.inner.home).map_err(Sentence::quoted)?;
        self.take_identity(key);
        Ok(())
    }

    /// This device's identity was replaced by another part of this process (a phone's own reset, which this desk shares):
    /// the new key is used from now on, and every phone is closed, for each to allow this device again.
    pub fn identity_replaced(&self) -> Result<(), Sentence> {
        let key = identity::load(&self.inner.home).map_err(Sentence::quoted)?;
        self.take_identity(key);
        Ok(())
    }

    fn take_identity(&self, key: SecretKey) {
        *self.inner.key.lock().unwrap_or_else(|e| e.into_inner()) = key;
        let opened = self.close_all();
        let desk = self.clone();
        self.inner.runtime.spawn(async move {
            for opened in opened {
                opened.close().await;
            }
            if let Some(endpoint) = desk.inner.endpoint.lock().await.take() {
                endpoint.close().await;
            }
            desk.inner.reconnect.send_replace(());
            desk.say(
                Tone::Warn,
                sentence!("This device has a new identity: each device must allow it again"),
            );
        });
        self.bump();
    }

    /// Stop every opening and following, mark every phone closed, and hand over what is open, for the caller to close.
    fn close_all(&self) -> Vec<Opened> {
        let mut state = self.state();
        if let Some(logcat) = state.logcat.take() {
            logcat.task.abort();
        }
        // Followed again from the endpoint there is now, by the next look (see `follow_paired`); what each said is kept
        // until then.
        for (_, task) in state.followers.drain() {
            task.abort();
        }
        state
            .links
            .values_mut()
            .filter_map(|link| {
                if let Some(task) = link.task.take() {
                    task.abort();
                }
                link.state = LinkState::Off;
                link.opened.take()
            })
            .collect()
    }

    pub fn profile(&self) -> Profile {
        match &self.inner.default_name {
            Some(name) => Profile::load_or(&self.inner.home, || name.clone()),
            None => Profile::load(&self.inner.home),
        }
    }

    pub fn set_name(&self, name: &str) -> Result<(), Sentence> {
        Profile::set_name(&self.inner.home, name)?;
        self.say(
            Tone::Info,
            sentence!(
                "This computer is called \u{201c}{name}\u{201d} now",
                name = name.trim()
            ),
        );
        Ok(())
    }

    #[cfg(feature = "desktop")]
    pub fn set_picture(&self, path: &Path) -> Result<(), Sentence> {
        Profile::set_picture_file(&self.inner.home, path)?;
        self.say(Tone::Info, sentence!("This computer has a new picture"));
        Ok(())
    }

    pub fn clear_picture(&self) -> Result<(), Sentence> {
        Profile::clear_picture(&self.inner.home)?;
        self.bump();
        Ok(())
    }

    /// Write a line to the console.
    pub fn say(&self, tone: Tone, text: impl Into<Said>) {
        let mut state = self.state();
        push_line(&mut state, tone, text.into());
        drop(state);
        self.bump();
    }

    pub fn console(&self) -> Vec<ConsoleLine> {
        self.state().console.iter().rev().cloned().collect()
    }

    pub fn clear_console(&self) {
        self.state().console.clear();
        self.bump();
    }

    /// The followed phone's log, newest first.
    pub fn log(&self) -> Vec<ConsoleLine> {
        self.state().log.iter().rev().cloned().collect()
    }

    pub fn clear_log(&self) {
        self.state().log.clear();
        self.bump();
    }

    pub fn phones(&self) -> Vec<PhoneView> {
        let here: HashSet<String> = self
            .found_here()
            .iter()
            .map(|found| found.key.to_string())
            .collect();
        let state = self.state();
        self.inner
            .phones
            .list()
            .into_iter()
            .map(|phone| PhoneView {
                here: here.contains(&phone.key),
                state: state
                    .links
                    .get(&phone.key)
                    .map_or(LinkState::Off, |link| link.state.clone()),
                pairing: state.pairings.get(&phone.key).map(|p| p.state.clone()),
                presence: if phone.paired {
                    state.presence.get(&phone.key).copied()
                } else {
                    None
                },
                phone,
            })
            .collect()
    }

    /// Remember the phone a connect code names. Its key.
    pub fn add_phone(&self, code: &str) -> Result<String, Sentence> {
        let key = self.inner.phones.add(code)?;
        self.say(Tone::Info, sentence!("Device {key} added", key = &key[..8]));
        // A phone added is a phone wanted: the pairing starts at once, and both people compare the code.
        self.pair(&key);
        Ok(key)
    }

    /// The devices found on this network that are not this one and not kept here yet, by name. Listening starts the first
    /// time this is asked. A device already kept that announces other addresses gets its connect code updated, so that it is
    /// reached where it is now.
    pub fn nearby(&self) -> Vec<Found> {
        self.update_addresses(self.found_here(), &self.inner.phones.list())
    }

    fn update_addresses(&self, found: Vec<Found>, kept: &[Phone]) -> Vec<Found> {
        let own = peer_key(self.key().public());
        let mut new = Vec::new();
        for device in found {
            if device.key == own {
                continue;
            }
            let key = device.key.to_string();
            match kept.iter().find(|phone| phone.key == key) {
                Some(phone) => {
                    let code = crate::connect_code(&device.key, &device.addrs);
                    if phone.code != code && !phone.has_dns() {
                        let _ = self.inner.phones.refresh_local(&key, &code);
                    }
                }
                None => new.push(device),
            }
        }
        new
    }

    fn looking(&self) -> MutexGuard<'_, Option<Result<Looking, Sentence>>> {
        self.inner.looking.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether this device sleeps now, as far as anything tells.
    fn sleeps(&self) -> bool {
        let sleeping = self
            .inner
            .sleeping
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        sleeping.as_ref().is_some_and(|asleep| *asleep.borrow())
    }

    /// Every device announced on this network now, kept here or not. Listening starts the first time this is asked.
    fn found_here(&self) -> Vec<Found> {
        let mut looking = self.looking();
        if self.sleeps() {
            return Vec::new();
        }
        let looking = looking.get_or_insert_with(|| {
            let inner = Arc::downgrade(&self.inner);
            Looking::start(move || {
                if let Some(inner) = inner.upgrade() {
                    inner.changed.send_modify(|n| *n = n.wrapping_add(1));
                    inner.reconnect.send_replace(());
                    inner.announced.send_replace(());
                }
            })
        });
        match looking {
            Ok(looking) => looking.found(),
            Err(_) => Vec::new(),
        }
    }

    /// Discovery only sees the local network. A paired device can also prove it is reachable
    /// through its authenticated presence stream, including when it is on another network.
    pub fn connect_present(&self) {
        if self.sleeps() {
            return;
        }
        let found = self.found_here();
        let phones = self.inner.phones.list();
        let mut present: Vec<String> = found.iter().map(|f| f.key.to_string()).collect();
        // A restarted phone may have a new address. connect and follow read its updated code when dialing.
        self.update_addresses(found, &phones);
        let (links, waiting, asleep) = {
            let state = self.state();
            let asleep: HashSet<String> = state
                .presence
                .iter()
                .filter(|(_, presence)| **presence == Presence::Sleeping)
                .map(|(key, _)| key.clone())
                .collect();
            present.extend(
                state
                    .presence
                    .iter()
                    .filter_map(|(key, status)| match status {
                        Presence::Online | Presence::Sleeping => Some(key.clone()),
                        Presence::Offline => None,
                    }),
            );
            let now = Instant::now();
            let links: HashMap<String, LinkState> = state
                .links
                .iter()
                .map(|(key, link)| (key.clone(), link.state.clone()))
                .collect();
            let waiting: HashSet<String> = state
                .links
                .iter()
                .filter(|(_, link)| link.retry_at.is_some_and(|at| at > now))
                .map(|(key, _)| key.clone())
                .collect();
            (links, waiting, asleep)
        };
        // A phone that sleeps is opened by a press, or when it wakes (see [`let_sleep`]).
        let awake: Vec<Phone> = phones
            .iter()
            .filter(|phone| phone.is_computer() || !asleep.contains(&phone.key))
            .cloned()
            .collect();
        for key in to_connect(&awake, &present, &links, &waiting) {
            self.connect(&key);
        }
        self.follow_paired(phones);
    }

    /// Follow the paired devices only while this device is awake: `sleeping` says `true` while it sleeps. A connection
    /// kept to each of them from a phone in a pocket shows nothing to anyone and keeps both ends busy. Nor does it then
    /// listen for the devices on its network. Said before the first device is followed.
    pub fn follow_while_awake(&self, sleeping: watch::Receiver<bool>) {
        let inner = Arc::downgrade(&self.inner);
        let mut told = sleeping.clone();
        self.inner.runtime.spawn(async move {
            while told.changed().await.is_ok() {
                let asleep = *told.borrow_and_update();
                let Some(desk) = inner.upgrade().map(|inner| Desk { inner }) else {
                    return;
                };
                if !asleep {
                    desk.connect_present();
                    desk.bump();
                    continue;
                }
                desk.looking().take();
            }
        });
        *self
            .inner
            .sleeping
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(sleeping);
    }

    /// Follow every paired device, each by a task of its own that keeps a connection to it and hears whether it is there
    /// and awake, and stop following the ones no longer paired.
    fn follow_paired(&self, phones: Vec<Phone>) {
        let paired: Vec<String> = phones
            .into_iter()
            .filter(|phone| phone.paired)
            .map(|phone| phone.key)
            .collect();
        let mut state = self.state();
        state.followers.retain(|key, task| {
            let keep = paired.contains(key) && !task.is_finished();
            if !keep {
                task.abort();
            }
            keep
        });
        let before = state.presence.len();
        state.presence.retain(|key, _| paired.contains(key));
        let forgotten = state.presence.len() != before;
        for key in paired {
            if let std::collections::hash_map::Entry::Vacant(slot) = state.followers.entry(key) {
                let task = self
                    .inner
                    .runtime
                    .spawn(follow(Arc::downgrade(&self.inner), slot.key().clone()));
                slot.insert(task);
            }
        }
        drop(state);
        if forgotten {
            self.bump();
        }
    }

    /// Whether the kept device `key` said it is a computer, open or not.
    fn computer(&self, key: &str) -> bool {
        self.inner
            .phones
            .get(key)
            .is_ok_and(|phone| phone.is_computer())
    }

    /// What a followed device is now. When it comes or goes, the moment is kept as when it was last reached.
    fn set_presence(&self, key: &str, presence: Presence) {
        let before = self.state().presence.insert(key.to_owned(), presence);
        if before == Some(presence) {
            return;
        }
        if presence == Presence::Sleeping
            && !self.computer(key)
            && self.state().asleep.insert(key.to_owned())
        {
            self.inner
                .runtime
                .spawn(let_sleep(Arc::downgrade(&self.inner), key.to_owned()));
        }
        let there = |p: Option<Presence>| matches!(p, Some(Presence::Online | Presence::Sleeping));
        if there(before) != there(Some(presence)) {
            let _ = self.inner.phones.answered(key, None, now());
            if there(Some(presence)) {
                // It is back: what kept it from opening may be gone with its absence, so it is not kept waiting.
                if let Some(link) = self.state().links.get_mut(key) {
                    link.forget_failures();
                }
                self.inner.reconnect.send_replace(());
                self.hear_offers(key);
            }
        }
        self.bump();
    }

    /// Asks a device that came what it lets this one do: what it offers may be another since it was last asked.
    fn hear_offers(&self, key: &str) {
        let (desk, key) = (self.clone(), key.to_owned());
        self.inner.runtime.spawn(async move {
            let Ok(phone) = desk.inner.phones.get(&key) else {
                return;
            };
            let Ok((_, address)) = crate::parse_connect_code(&phone.code) else {
                return;
            };
            let Ok(endpoint) = desk.endpoint().await else {
                return;
            };
            let card = desk.profile().card();
            if let Ok(welcome) = control::hello(&endpoint, address, card).await
                && welcome.offered != phone.offers
                && desk.inner.phones.offered(&key, &welcome.offered).is_ok()
            {
                desk.bump();
            }
        });
    }

    /// Reopen paired devices that want it when discovery or their presence stream reports them reachable.
    pub fn keep_connected(&self) {
        let inner = Arc::downgrade(&self.inner);
        let mut reconnect = self.inner.reconnect.subscribe();
        self.inner.runtime.spawn(async move {
            loop {
                // Coalesce announcements and pace retries. Consume changes only up to the start of this pass.
                tokio::time::sleep(Duration::from_secs(5)).await;
                reconnect.borrow_and_update();
                let Some(live) = inner.upgrade() else { return };
                Desk { inner: live }.connect_present();
                // Until a device, a pairing or an attempted connection changes, or the desk goes away.
                if reconnect.changed().await.is_err() {
                    return;
                }
            }
        });
    }

    /// Keep the device `key` found on this network, as [`Desk::add_phone`] would with its connect code. Its key.
    pub fn add_found(&self, key: &str) -> Result<String, Sentence> {
        let key: PeerKey = key.parse()?;
        let device = self
            .nearby()
            .into_iter()
            .find(|device| device.key == key)
            .ok_or(sentence!(
                "that device is not announced on this network any more"
            ))?;
        let code = crate::connect_code(&device.key, &device.addrs);
        let key = self.inner.phones.add_found(&code, &device.name)?;
        self.say(Tone::Info, sentence!("{name} added", name = &device.name));
        self.pair(&key);
        Ok(key)
    }

    /// Ask the device `key` to be called `name`. The name is the device's own, kept there: nothing is changed here until
    /// it answers with who it is now, and nothing is kept to be sent later. So it has to let this device in (be paired)
    /// and be there.
    pub fn rename_phone(&self, key: &str, name: &str) -> Result<(), Sentence> {
        let name = crate::profile::valid_name(name)?;
        self.change_card(key, OwnChange::Name(name))
    }

    /// Ask the device `key` to wear the picture in the file at `path`, or none; as [`Desk::rename_phone`] asks for a name.
    #[cfg(feature = "desktop")]
    pub fn set_phone_picture(&self, key: &str, path: Option<&Path>) -> Result<(), Sentence> {
        let pixels = match path {
            Some(path) => Some(picture::read(path)?),
            None => None,
        };
        self.change_card(key, OwnChange::Picture(pixels))
    }

    /// Ask the device `key` to wear no picture.
    pub fn clear_phone_picture(&self, key: &str) -> Result<(), Sentence> {
        self.change_card(key, OwnChange::Picture(None))
    }

    fn change_card(&self, key: &str, change: OwnChange) -> Result<(), Sentence> {
        let phone = self.inner.phones.get(key)?;
        if !phone.paired {
            return Err(sentence!(
                "{name} is not paired with this device. Its name and picture are its own: only a device it lets in can \
                 change them.",
                name = &phone.name
            ));
        }
        if self.state().presence.get(&phone.key) == Some(&Presence::Offline) {
            return Err(sentence!(
                "{name} is not there now. Its name and picture are its own, changed while it can be reached.",
                name = &phone.name
            ));
        }
        let (_, address) = crate::parse_connect_code(&phone.code)?;
        let desk = self.clone();
        self.inner.runtime.spawn(async move {
            let asked = match desk.endpoint().await {
                Ok(endpoint) => card_change::change(&endpoint, address, change.clone())
                    .await
                    .map_err(Sentence::from),
                Err(error) => Err(error),
            };
            match asked {
                Ok(card) => {
                    let said = match &change {
                        OwnChange::Name(_) => {
                            sentence!(
                                "{before} is called \u{201c}{name}\u{201d} now",
                                before = &phone.name,
                                name = &card.name
                            )
                        }
                        OwnChange::Picture(Some(_)) => {
                            sentence!("{name} has a new picture", name = &card.name)
                        }
                        OwnChange::Picture(None) => {
                            sentence!("{name} has no picture now", name = &card.name)
                        }
                    };
                    if let Err(error) = desk.inner.phones.answered(&phone.key, Some(&card), now()) {
                        desk.say(
                            Tone::Warn,
                            sentence!("{name}: {reason}", name = &phone.name, reason = error),
                        );
                    }
                    desk.say(Tone::Info, said);
                }
                Err(error) => desk.say(
                    Tone::Warn,
                    sentence!(
                        "{name} was not changed: {reason}",
                        name = &phone.name,
                        reason = error
                    ),
                ),
            }
        });
        Ok(())
    }

    /// Unpair the phone `key` and forget it here. The phone is told, when it can be reached, so that it forgets this device
    /// too; it is forgotten here whether or not it could be told.
    pub fn forget_phone(&self, key: &str) -> Result<(), Sentence> {
        self.disconnect(key);
        self.cancel_pairing(key);
        let phone = self.inner.phones.get(key)?;
        if phone.paired
            && let Ok((_, address)) = crate::parse_connect_code(&phone.code)
        {
            let desk = self.clone();
            let name = phone.name.clone();
            self.inner.runtime.spawn(async move {
                let Ok(endpoint) = desk.endpoint().await else {
                    return;
                };
                match pair::unpair(&endpoint, address).await {
                    Ok(()) => desk.say(
                        Tone::Info,
                        sentence!("{name} forgot this device too", name = name),
                    ),
                    Err(_) => desk.say(
                        Tone::Warn,
                        sentence!(
                            "{name} could not be told: unpair this device on it as well",
                            name = name
                        ),
                    ),
                }
            });
        }
        self.inner.phones.forget(key)?;
        self.let_go(key);
        Ok(())
    }

    /// Nothing of a device that is kept no more stays here.
    fn let_go(&self, key: &str) {
        self.follow_paired(self.inner.phones.list());
        let mut state = self.state();
        if state.target.as_deref() == Some(key) {
            state.target = None;
        }
        state.links.remove(key);
        state.runs.retain(|run| run.key != key);
        drop(state);
        self.bump();
    }

    /// Another program of this person changed what is kept of the devices: one that is kept no more is closed, and a new one
    /// is followed and opened as if it had been added here.
    pub fn look(&self) -> Result<(), Sentence> {
        let kept = self.inner.phones.load()?;
        let mut gone: Vec<String> = self.state().links.keys().cloned().collect();
        gone.retain(|key| !kept.iter().any(|phone| phone.key == *key));
        for key in &gone {
            self.disconnect(key);
            self.cancel_pairing(key);
            self.let_go(key);
        }
        self.inner.reconnect.send_replace(());
        self.bump();
        Ok(())
    }

    /// Whether the device `key` at `address` lets this one in already, and keeps what it said when it does.
    async fn let_in(
        &self,
        endpoint: &Endpoint,
        key: &str,
        address: athena_net::EndpointAddr,
    ) -> Result<bool, Sentence> {
        match control::hello(endpoint, address, self.profile().card()).await {
            Ok(welcome) if !welcome.offered.is_empty() => {
                let phones = &self.inner.phones;
                phones.answered(key, welcome.card.as_ref(), now())?;
                phones.offered(key, &welcome.offered)?;
                Ok(true)
            }
            Ok(_) | Err(ControlError::Refused | ControlError::Protocol) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Pair with the phone `key`, which must be near (on this network): both screens show the same five numbers, and the person
    /// taps them in one order here ([`Desk::answer_pairing`]) and in the same order on the phone. Once paired it is connected,
    /// and from then on by itself.
    pub fn pair(&self, key: &str) {
        if self.state().pairings.contains_key(key) {
            return;
        }
        let Ok(phone) = self.inner.phones.get(key) else {
            return;
        };
        let address = match crate::parse_connect_code(&phone.code) {
            Ok((_, address)) => address,
            Err(error) => {
                self.say(Tone::Bad, error);
                return;
            }
        };
        let desk = self.clone();
        let key_owned = key.to_owned();
        // Held until the task is in the table, so that a code shown at once finds its place.
        let mut state = self.state();
        let task = self.inner.runtime.spawn(async move {
            let key = key_owned;
            let shown = {
                let desk = desk.clone();
                let key = key.clone();
                move |numbers: [u8; athena_core::pairing::COUNT]| {
                    let (answer, answered) = oneshot::channel();
                    if let Some(pairing) = desk.state().pairings.get_mut(&key) {
                        pairing.state = PairingState::Choose {
                            numbers: numbers.to_vec(),
                        };
                        pairing.answer = Some(answer);
                    }
                    desk.bump();
                    answered
                }
            };
            let outcome = async {
                let endpoint = desk.endpoint().await?;
                // A server has no screen to tap numbers on: its person let this device in there (`athena grant`).
                if phone.given && desk.let_in(&endpoint, &key, address.clone()).await? {
                    return Ok(None);
                }
                desk.say(
                    Tone::Info,
                    sentence!(
                        "Pairing with {name}: tap the same sequence on both screens",
                        name = &phone.name
                    ),
                );
                pair::pair(&endpoint, address, desk.profile().card(), shown)
                    .await
                    .map(Some)
                    .map_err(Sentence::from)
            }
            .await;
            desk.state().pairings.remove(&key);
            let name = desk.name_of(&key);
            match outcome {
                Ok(paired) => {
                    if let Some(paired) = paired {
                        let _ = desk
                            .inner
                            .phones
                            .answered(&key, paired.card.as_ref(), now());
                        let _ = desk.inner.phones.set_paired(&key, true);
                    }
                    let _ = desk.inner.phones.set_auto(&key, true);
                    desk.say(
                        Tone::Good,
                        sentence!("Paired with {name}", name = desk.name_of(&key)),
                    );
                    desk.connect(&key);
                    desk.inner.reconnect.send_replace(());
                }
                Err(why) => desk.say(
                    Tone::Bad,
                    sentence!("{name}: {reason}", name = name, reason = why),
                ),
            }
            desk.bump();
        });
        state.pairings.insert(
            key.to_owned(),
            Pairing {
                state: PairingState::Asking,
                answer: None,
                task,
            },
        );
        drop(state);
        self.bump();
    }

    /// This person tapped `sequence` for the pairing with the phone `key`, or (none) cancelled it. Cancelling ends the
    /// pairing wherever it is: while the phone is still being reached, while the numbers are shown, and after this person
    /// tapped theirs. A sequence is taken only while numbers are shown for it.
    pub fn answer_pairing(&self, key: &str, sequence: Option<Vec<u8>>) {
        let mut state = self.state();
        let Some(pairing) = state.pairings.get_mut(key) else {
            return;
        };
        match (pairing.answer.take(), sequence) {
            (Some(answer), sequence) => {
                if sequence.is_some() {
                    pairing.state = PairingState::Answered;
                }
                // Told to the phone as well: its screen stops asking at once.
                let _ = answer.send(sequence);
            }
            (None, None) => {
                drop(state);
                return self.cancel_pairing(key);
            }
            (None, Some(_)) => return,
        }
        drop(state);
        self.bump();
    }

    /// Stop a pairing in progress with the phone `key`; nothing is paired. The connection it was made over ends with it, so
    /// the phone stops asking too.
    pub fn cancel_pairing(&self, key: &str) {
        let pairing = self.state().pairings.remove(key);
        if let Some(pairing) = pairing {
            pairing.task.abort();
            self.say(
                Tone::Info,
                sentence!("Pairing with {name} cancelled", name = self.name_of(key)),
            );
        }
    }

    /// Go out from the endpoint `source` gives while it gives one: this device's own host, so that the device is one endpoint
    /// to the network. Two endpoints with one key would push each other out at the relay, and the host would not be reached
    /// there. Call [`Desk::endpoint_changed`] when the host starts or stops.
    pub fn share_endpoint(&self, source: impl Fn() -> Option<Endpoint> + Send + Sync + 'static) {
        *self.inner.shared.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(source));
    }

    /// This device's host started or stopped, or its person chose another network: every device is closed and the desk's
    /// own endpoint let go, so that the next connection goes out from the endpoint there is now. Devices kept connected by
    /// themselves come back at once.
    pub fn endpoint_changed(&self) {
        let opened = self.close_all();
        let desk = self.clone();
        self.inner.runtime.spawn(async move {
            for opened in opened {
                opened.close().await;
            }
            if let Some(endpoint) = desk.inner.endpoint.lock().await.take() {
                endpoint.close().await;
            }
            desk.connect_present();
        });
        self.bump();
    }

    /// The endpoint this desk opened for itself, while there is one.
    pub fn endpoint_now(&self) -> Option<Endpoint> {
        let slot = self.inner.endpoint.try_lock().ok()?;
        slot.clone().filter(|e| !e.is_closed())
    }

    async fn endpoint(&self) -> Result<Endpoint, Sentence> {
        let shared = self
            .inner
            .shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(endpoint) = shared
            .and_then(|source| source())
            .filter(|e| !e.is_closed())
        {
            return Ok(endpoint);
        }
        let mut slot = self.inner.endpoint.lock().await;
        if let Some(endpoint) = slot.as_ref().filter(|e| !e.is_closed()) {
            return Ok(endpoint.clone());
        }
        // As this device's person chose, read now: the choice may have changed since the last endpoint (see
        // [`Desk::endpoint_changed`]). Pairing needs the other device beside this one whatever it says.
        let network = Choices::read(&self.inner.settings)?.network()?;
        let endpoint = bind(self.key(), network).await.map_err(Sentence::quoted)?;
        *slot = Some(endpoint.clone());
        Ok(endpoint)
    }

    fn name_of(&self, key: &str) -> String {
        self.inner
            .phones
            .get(key)
            .map(|phone| phone.name)
            .unwrap_or_else(|_| key.get(..8).unwrap_or(key).to_owned())
    }

    fn set_link(&self, key: &str, state: LinkState) {
        let mut all = self.state();
        let link = all.links.entry(key.to_owned()).or_insert(Link {
            state: LinkState::Off,
            task: None,
            opened: None,
            failures: 0,
            retry_at: None,
        });
        link.state = state;
        drop(all);
        self.bump();
    }

    /// Open the phone `key` for `adb`. Nothing happens while it is already opening or open.
    pub fn connect(&self, key: &str) {
        {
            let state = self.state();
            if let Some(link) = state.links.get(key)
                && matches!(link.state, LinkState::Opening(_) | LinkState::Open { .. })
            {
                return;
            }
        }
        let Ok(phone) = self.inner.phones.get(key) else {
            return;
        };
        // Only a paired phone lets this device in: one that is not is paired first, beside it.
        if !phone.paired {
            self.pair(key);
            return;
        }
        // Connected once, by a press or by itself: it is connected by itself again whenever it is reachable.
        if !phone.auto {
            let _ = self.inner.phones.set_auto(key, true);
        }
        let name = self.name_of(key);
        self.set_link(key, LinkState::Opening(sentence!("Asking the device")));
        self.say(Tone::Info, sentence!("Connecting to {name}", name = name));
        let desk = self.clone();
        let key_owned = key.to_owned();
        let task = self.inner.runtime.spawn(async move {
            let key = key_owned;
            let result = async {
                let endpoint = desk.endpoint().await?;
                let card = desk.profile().card();
                let step = |step| {
                    let (state, said) = match step {
                        Step::Asking => (LinkState::Opening(sentence!("Asking the device")), None),
                        Step::Tunnel(at) => (
                            LinkState::Opening(sentence!("Connecting adb")),
                            Some(sentence!("Tunnel open at {address}", address = at)),
                        ),
                        Step::Adb => (LinkState::Opening(sentence!("Connecting adb")), None),
                    };
                    desk.set_link(&key, state);
                    if let Some(said) = said {
                        desk.say(Tone::Info, said);
                    }
                };
                // A computer gives its own `adb` a port; a phone has no `adb`, and keeps the way in this process.
                #[cfg(feature = "desktop")]
                let opened =
                    session::open(&endpoint, &desk.inner.phones, &key, card, 0, true, step).await;
                #[cfg(not(feature = "desktop"))]
                let opened =
                    session::open_direct(&endpoint, &desk.inner.phones, &key, card, step).await;
                opened
            }
            .await;
            let name = desk.name_of(&key);
            match result {
                Ok(opened) => {
                    let serial = opened.serial.clone();
                    {
                        let mut state = desk.state();
                        if let Some(link) = state.links.get_mut(&key) {
                            link.state = LinkState::Open {
                                serial: serial.clone(),
                                since: now(),
                            };
                            link.opened = Some(opened);
                            link.task = None;
                            link.forget_failures();
                        }
                        // It lets this device in: numbers still shown for it wait for nobody.
                        if let Some(pairing) = state.pairings.remove(&key) {
                            pairing.task.abort();
                        }
                        let target_open = state
                            .target
                            .as_ref()
                            .and_then(|target| state.links.get(target))
                            .is_some_and(|link| matches!(link.state, LinkState::Open { .. }));
                        if !target_open {
                            state.target = Some(key.clone());
                        }
                    }
                    if serial.is_empty() {
                        desk.say(Tone::Good, sentence!("{name} is open", name = name));
                    } else {
                        desk.say(
                            Tone::Good,
                            sentence!(
                                "{name} is open: adb -s {serial}",
                                name = name,
                                serial = &serial
                            ),
                        );
                    }
                }
                Err(why) => {
                    // The phone unpaired this device (or forgot it): it is paired no more here either, and not asked again by
                    // itself until it is paired again.
                    if why == session::NotOpen::NotPaired {
                        let _ = desk.inner.phones.set_paired(&key, false);
                        let _ = desk.inner.phones.set_auto(&key, false);
                    }
                    let why = Sentence::from(why);
                    desk.set_link(&key, LinkState::Failed(why.clone()));
                    let wait = desk.state().links.get_mut(&key).map(|link| {
                        link.failures = link.failures.saturating_add(1);
                        let wait = retry_wait(link.failures);
                        link.retry_at = Some(Instant::now() + wait);
                        wait
                    });
                    // Tried again by itself once the wait is over, and not before (see `to_connect`).
                    if let Some(wait) = wait {
                        let inner = Arc::downgrade(&desk.inner);
                        desk.inner.runtime.spawn(async move {
                            tokio::time::sleep(wait).await;
                            if let Some(inner) = inner.upgrade() {
                                inner.reconnect.send_replace(());
                            }
                        });
                    }
                    desk.say(
                        Tone::Bad,
                        sentence!("{name}: {reason}", name = name, reason = why),
                    );
                }
            }
        });
        if let Some(link) = self.state().links.get_mut(key) {
            link.task = Some(task);
        }
    }

    /// Close the phone `key`: `adb` is disconnected and the port closed; an opening in progress is stopped.
    pub fn disconnect(&self, key: &str) {
        // Closed by the person: it stays closed until they connect it again.
        let _ = self.inner.phones.set_auto(key, false);
        let (task, opened, logcat) = {
            let mut state = self.state();
            let Some(link) = state.links.get_mut(key) else {
                return;
            };
            let was = std::mem::replace(&mut link.state, LinkState::Off);
            link.forget_failures();
            let (task, opened) = (link.task.take(), link.opened.take());
            let logcat = if state.logcat.as_ref().is_some_and(|l| l.key == key) {
                state.logcat.take()
            } else {
                None
            };
            if was == LinkState::Off && task.is_none() && opened.is_none() {
                return;
            }
            (task, opened, logcat)
        };
        if let Some(task) = task {
            task.abort();
        }
        if let Some(logcat) = logcat {
            logcat.task.abort();
        }
        let name = self.name_of(key);
        if let Some(opened) = opened {
            let desk = self.clone();
            self.inner.runtime.spawn(async move {
                opened.close().await;
                desk.say(Tone::Info, sentence!("{name} closed", name = name));
            });
        } else {
            self.bump();
        }
    }

    /// Close the open devices that `which` picks, run no command and whose log nobody follows. They stay wanted: unlike
    /// after [`Desk::disconnect`], they are opened again by themselves.
    async fn close_unused(&self, which: impl Fn(&str) -> bool) {
        let closing: Vec<Opened> = {
            let mut state = self.state();
            let State {
                links,
                runs,
                logcat,
                ..
            } = &mut *state;
            links
                .iter_mut()
                .filter(|(key, link)| {
                    which(key)
                        && matches!(link.state, LinkState::Open { .. })
                        && !runs.iter().any(|run| run.view.running && run.key == **key)
                        && logcat.as_ref().is_none_or(|log| log.key != **key)
                })
                .filter_map(|(_, link)| {
                    link.state = LinkState::Off;
                    link.opened.take()
                })
                .collect()
        };
        for opened in closing {
            opened.close().await;
        }
        self.bump();
    }

    /// Close every phone and wait until each is closed: for the end of the program.
    pub fn shutdown(&self) {
        let opened = self.close_all();
        let desk = self.clone();
        self.inner.runtime.block_on(async move {
            for opened in opened {
                opened.close().await;
            }
            if let Some(endpoint) = desk.inner.endpoint.lock().await.take() {
                endpoint.close().await;
            }
        });
    }

    /// The device the terminal and the console's log speak to: the one chosen while it is open, else the first open one
    /// in the order they are listed.
    pub fn target(&self) -> Option<String> {
        let listed = self.inner.phones.list();
        let state = self.state();
        let open = |key: &str| {
            state
                .links
                .get(key)
                .is_some_and(|link| matches!(link.state, LinkState::Open { .. }))
        };
        state.target.clone().filter(|key| open(key)).or_else(|| {
            listed
                .iter()
                .find(|phone| open(&phone.key))
                .map(|phone| phone.key.clone())
        })
    }

    pub fn set_target(&self, key: &str) {
        self.state().target = Some(key.to_owned());
        self.bump();
    }

    #[cfg(feature = "desktop")]
    fn open_serial(&self, key: &str) -> Option<String> {
        match &self.state().links.get(key)?.state {
            LinkState::Open { serial, .. } => Some(serial.clone()),
            _ => None,
        }
    }

    /// The computer `key`'s commands, when it is open.
    pub fn open_shell(&self, key: &str) -> Option<Direct> {
        let state = self.state();
        let link = state.links.get(key)?;
        matches!(link.state, LinkState::Open { .. })
            .then(|| link.opened.as_ref()?.shell().cloned())
            .flatten()
    }

    /// The commands of the computer `key` from this desk's endpoint, open here or not: for what runs beside the service.
    #[cfg(all(feature = "desktop", unix))]
    pub async fn lend_shell(&self, key: &str) -> Result<Option<Direct>, Sentence> {
        if let Some(open) = self.open_shell(key) {
            return Ok(Some(open));
        }
        let endpoint = self.endpoint().await?;
        crate::shell_link::reach(&self.inner.home, &endpoint, key).await
    }

    /// A named service of another device from this desk's endpoint, for a program that runs beside the service.
    #[cfg(all(feature = "desktop", unix))]
    pub async fn lend_service(&self, wanted: &Wanted) -> Result<Stream, Refusal> {
        let endpoint = self.endpoint().await?;
        let links = &self.inner.services;
        links.open(&self.inner.home, &endpoint, wanted).await
    }

    /// Whether the device `key` is a computer that is open: the terminal runs its commands, and it has no phone log.
    pub fn is_computer(&self, key: &str) -> bool {
        self.open_shell(key).is_some()
    }

    /// The phone `key`'s way in this process, when it is open that way (on a phone).
    pub fn open_direct(&self, key: &str) -> Option<Direct> {
        let state = self.state();
        let link = state.links.get(key)?;
        matches!(link.state, LinkState::Open { .. })
            .then(|| link.opened.as_ref()?.direct().cloned())
            .flatten()
    }

    /// Run `line` on the target phone: a shell command, or an `adb …` command for it (a phone runs `adb shell …` only).
    ///
    /// On `key` and no other: whoever typed the line meant that device, and it may have gone away since.
    pub fn run(&self, key: &str, line: &str) -> Result<(), Sentence> {
        let line = line.trim();
        if line.is_empty() {
            return Ok(());
        }
        let key = key.to_owned();
        let not_open = || self.not_open(&key);
        let work = match self.open_direct(&key) {
            // A computer runs the line as it is, with its own shell.
            _ if let Some(shell) = self.open_shell(&key) => Work::Shell(shell, line.to_owned()),
            Some(direct) => Work::Direct(direct, shell_command(line)?),
            #[cfg(feature = "desktop")]
            None => Work::Adb(adb::arguments(
                &self.open_serial(&key).ok_or_else(not_open)?,
                line,
            )?),
            #[cfg(not(feature = "desktop"))]
            None => return Err(not_open()),
        };
        let (stop, stopped) = oneshot::channel();
        let id = {
            let mut state = self.state();
            state.next_run += 1;
            let id = state.next_run;
            state.runs.push_back(Run {
                view: RunView {
                    id,
                    phone: self.name_of(&key),
                    line: line.to_owned(),
                    output: Said::default(),
                    running: true,
                    code: None,
                    cut: false,
                    at: now(),
                },
                key: key.clone(),
                stop: Some(stop),
            });
            // Each device keeps its own: a busy one does not push another's out.
            while state.runs.iter().filter(|run| run.key == key).count() > RUNS
                && let Some(oldest) = state.runs.iter().position(|run| run.key == key)
            {
                state.runs.remove(oldest);
            }
            id
        };
        self.bump();
        let desk = self.clone();
        self.inner.runtime.spawn(async move {
            let result = match work {
                Work::Direct(direct, command) => run_direct(&direct, &command, stopped).await,
                Work::Shell(shell, command) => run_shell(&shell, &command, stopped).await,
                #[cfg(feature = "desktop")]
                Work::Adb(args) => adb::run(&args, RUN_OUTPUT, RUN_TIME, stopped)
                    .await
                    .map(|output| (output.text, output.code, output.cut)),
            };
            let mut state = desk.state();
            if let Some(run) = state.runs.iter_mut().find(|run| run.view.id == id) {
                run.view.running = false;
                run.stop = None;
                match result {
                    Ok((text, code, cut)) => {
                        run.view.output = text.into();
                        run.view.code = code;
                        run.view.cut = cut;
                    }
                    Err(why) => run.view.output = why.into(),
                }
            }
            drop(state);
            desk.bump();
        });
        Ok(())
    }

    /// Run the program that is the first of `words` with the others on the device `key`, which has to be open, and wait until
    /// it ends or `stop` is ready. No shell of a person's is between, and it is not among [`Desk::runs`].
    pub async fn program(
        &self,
        key: &str,
        words: Vec<String>,
        stop: impl Future<Output = ()>,
    ) -> Result<Ran, Sentence> {
        if let Some(shell) = self.open_shell(key) {
            return program::on_computer(&shell, words, stop).await;
        }
        if let Some(direct) = self.open_direct(key) {
            return program::on_phone(direct.open().await?, &words, stop).await;
        }
        #[cfg(feature = "desktop")]
        if let Some(serial) = self.open_serial(key) {
            return program::by_adb(&serial, &words, stop).await;
        }
        Err(self.not_open(key))
    }

    fn not_open(&self, key: &str) -> Sentence {
        sentence!(
            "{name} is not open: connect it first",
            name = self.name_of(key)
        )
    }

    pub fn stop_run(&self, id: u64) {
        let mut state = self.state();
        if let Some(stop) = state
            .runs
            .iter_mut()
            .find(|run| run.view.id == id)
            .and_then(|run| run.stop.take())
        {
            let _ = stop.send(());
        }
    }

    /// The commands run on the device the terminal speaks to ([`Desk::target`]), newest first: each device has its own
    /// history. With no device open, those of every device.
    pub fn runs(&self) -> Vec<RunView> {
        self.runs_for(self.target().as_deref())
    }

    /// Use the same target as the device list in a published snapshot, even
    /// if a different device is selected while the history is being collected.
    pub fn runs_for(&self, target: Option<&str>) -> Vec<RunView> {
        self.state()
            .runs
            .iter()
            .rev()
            .filter(|run| target.is_none_or(|key| run.key == key))
            .map(|run| run.view.clone())
            .collect()
    }

    /// Forget the commands [`Desk::runs`] lists, but those still running.
    pub fn clear_runs(&self) {
        let target = self.target();
        self.state()
            .runs
            .retain(|run| run.view.running || target.as_ref().is_some_and(|key| run.key != *key));
        self.bump();
    }

    /// The phone whose log the console follows, if it follows one.
    pub fn logcat(&self) -> Option<String> {
        self.state().logcat.as_ref().map(|l| l.key.clone())
    }

    /// Follow the log of the phone `key` (any open phone, not only the terminal's target), or stop following (`None`). A
    /// different phone starts a fresh log: the lines of two phones are never mixed. A key that cannot be followed (a
    /// computer, a phone not open) is refused before anything changes: the log followed until then goes on.
    pub fn set_logcat(&self, key: Option<String>) -> Result<(), Sentence> {
        let Some(key) = key else {
            if let Some(logcat) = self.state().logcat.take() {
                logcat.task.abort();
            }
            self.bump();
            return Ok(());
        };
        if self.is_computer(&key) {
            return Err(sentence!(
                "{name} is a computer: it has no phone log",
                name = self.name_of(&key)
            ));
        }
        let not_open = || self.not_open(&key);
        let direct = self.open_direct(&key);
        #[cfg(feature = "desktop")]
        let serial = match &direct {
            Some(_) => None,
            None => Some(self.open_serial(&key).ok_or_else(not_open)?),
        };
        #[cfg(not(feature = "desktop"))]
        let serial: Option<String> = None;
        if direct.is_none() && serial.is_none() {
            return Err(not_open());
        }
        {
            let mut state = self.state();
            let before = state.logcat.take();
            if let Some(logcat) = &before {
                logcat.task.abort();
            }
            if before.as_ref().map(|logcat| &logcat.key) != Some(&key) {
                state.log.clear();
            }
        }
        let desk = self.clone();
        let task = match (direct, serial) {
            (Some(direct), _) => self.inner.runtime.spawn(async move {
                follow_direct(&desk, &direct).await;
                desk.say(Tone::Info, sentence!("The phone's log ended"));
            }),
            #[cfg(feature = "desktop")]
            (None, Some(serial)) => self.inner.runtime.spawn(async move {
                follow_adb(&desk, &serial).await;
                desk.say(Tone::Info, sentence!("The phone's log ended"));
            }),
            _ => return Err(not_open()),
        };
        let name = self.name_of(&key);
        self.state().logcat = Some(Logcat { key, task });
        self.say(
            Tone::Info,
            sentence!("Following the log of {name}", name = name),
        );
        Ok(())
    }
}

/// What a command is run with: this computer's `adb`, or the phone's way in this process.
enum Work {
    Direct(Direct, String),
    /// A computer's commands, and the line.
    Shell(Direct, String),
    #[cfg(feature = "desktop")]
    Adb(Vec<String>),
}

/// The shell command a terminal line is on a phone that speaks ADB in this process: the line itself, or what follows
/// `adb shell`. Any other `adb …` needs the `adb` program, which a phone does not have.
fn shell_command(line: &str) -> Result<String, Sentence> {
    let line = line.trim();
    let Some(rest) = line
        .strip_prefix("adb")
        .filter(|rest| rest.is_empty() || rest.starts_with(' '))
    else {
        return Ok(line.to_owned());
    };
    let rest = rest.trim_start();
    match rest.strip_prefix("shell") {
        Some(command) if command.starts_with(' ') && !command.trim().is_empty() => {
            Ok(command.trim().to_owned())
        }
        Some(_) if rest.trim() == "shell" => Err(sentence!(
            "give the command to run: an interactive shell is not offered here"
        )),
        _ => Err(sentence!(
            "from a phone, the terminal runs shell commands: `{line}` needs adb on a computer",
            line = line.to_string()
        )),
    }
}

/// Run `command` over the phone's way in this process: what it printed (cut at [`RUN_OUTPUT`]), its exit code when the phone
/// tells it, and whether the output was cut. Ends at [`RUN_TIME`] or when `stopped` is told.
async fn run_direct(
    direct: &Direct,
    command: &str,
    stopped: oneshot::Receiver<()>,
) -> Result<(String, Option<i32>, bool), Sentence> {
    let mut kept = Vec::new();
    let mut cut = false;
    let work = async {
        let stream = direct.open().await?;
        let output = |bytes: &[u8]| {
            let room = RUN_OUTPUT.saturating_sub(kept.len());
            if bytes.len() > room {
                cut = true;
            }
            kept.extend_from_slice(&bytes[..bytes.len().min(room)]);
        };
        let stop = async {
            let _ = stopped.await;
        };
        athena_adb::exec::exec(stream, command, output, stop)
            .await
            .map_err(Sentence::from)
    };
    let code = tokio::time::timeout(RUN_TIME, work).await.map_err(|_| {
        sentence!(
            "the command ran past {seconds} seconds and was ended",
            seconds = RUN_TIME.as_secs()
        )
    })??;
    Ok((String::from_utf8_lossy(&kept).into_owned(), code, cut))
}

/// Run `command` on a computer: what it printed (cut at [`RUN_OUTPUT`]), its exit code, and whether the output was cut. Ends
/// at [`RUN_TIME`] or when `stopped` is told; the computer then ends the command and what it started.
async fn run_shell(
    shell: &Direct,
    command: &str,
    stopped: oneshot::Receiver<()>,
) -> Result<(String, Option<i32>, bool), Sentence> {
    let mut kept = Vec::new();
    let mut cut = false;
    let work = async {
        let (tx, rx) = shell.open_bi().await?;
        let output = |bytes: &[u8]| {
            let room = RUN_OUTPUT.saturating_sub(kept.len());
            if bytes.len() > room {
                cut = true;
            }
            kept.extend_from_slice(&bytes[..bytes.len().min(room)]);
        };
        let stop = async {
            let _ = stopped.await;
        };
        athena_net::shell::run(tx, rx, command, output, stop).await
    };
    let code = tokio::time::timeout(RUN_TIME, work).await.map_err(|_| {
        sentence!(
            "the command ran past {seconds} seconds and was ended",
            seconds = RUN_TIME.as_secs()
        )
    })??;
    Ok((String::from_utf8_lossy(&kept).into_owned(), code, cut))
}

/// Follow the phone's log over its way in this process, a line at a time into the console; the window is told at most a few
/// times a second.
async fn follow_direct(desk: &Desk, direct: &Direct) {
    let stream = match direct.open().await {
        Ok(stream) => stream,
        Err(error) => {
            desk.say(
                Tone::Bad,
                sentence!("The log could not be followed: {reason}", reason = error),
            );
            return;
        }
    };
    let mut partial = Vec::new();
    let mut told = std::time::Instant::now();
    let output = |bytes: &[u8]| {
        partial.extend_from_slice(bytes);
        let mut state = desk.state();
        while let Some(end) = partial.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = partial.drain(..=end).collect();
            let text = String::from_utf8_lossy(&line).trim_end().to_owned();
            push_log(&mut state, text);
        }
        drop(state);
        if told.elapsed() >= Duration::from_millis(150) {
            told = std::time::Instant::now();
            desk.bump();
        }
    };
    if let Err(error) = athena_adb::exec::exec(
        stream,
        "logcat -v time -T 200",
        output,
        std::future::pending(),
    )
    .await
    {
        desk.say(
            Tone::Bad,
            sentence!("The log could not be followed: {reason}", reason = error),
        );
    }
    desk.bump();
}

/// Follow the phone's log with this computer's `adb`, a line at a time into the console; the window is told at most a few
/// times a second.
#[cfg(feature = "desktop")]
async fn follow_adb(desk: &Desk, serial: &str) {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let child = athena_net::outside::command(adb::program())
        .args(["-s", serial, "logcat", "-v", "time", "-T", "200"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => {
            desk.say(
                Tone::Bad,
                sentence!("The log could not be followed: {reason}", reason = error),
            );
            return;
        }
    };
    let Some(out) = child.stdout.take() else {
        return;
    };
    let mut lines = BufReader::new(out).lines();
    let mut tick = tokio::time::interval(Duration::from_millis(150));
    let mut fresh = false;
    loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    push_log(&mut desk.state(), line);
                    fresh = true;
                }
                _ => break,
            },
            _ = tick.tick() => if std::mem::take(&mut fresh) { desk.bump() },
        }
    }
}

fn push_line(state: &mut State, tone: Tone, text: Said) {
    state.console.push_back(ConsoleLine {
        at: now(),
        tone,
        text,
    });
    while state.console.len() > CONSOLE_LINES {
        state.console.pop_front();
    }
}

fn push_log(state: &mut State, text: String) {
    state.log.push_back(ConsoleLine {
        at: now(),
        tone: log_tone(&text),
        text: Said::Plain(text),
    });
    while state.log.len() > LOG_LINES {
        state.log.pop_front();
    }
}

/// The tone of a `logcat -v time` line (`MM-DD HH:MM:SS.mmm P/Tag(pid): message`) by its priority letter: errors and
/// fatals are bad, warnings warn, information informs, and debug and verbose lines are plain log.
pub fn log_tone(line: &str) -> Tone {
    let priority = line
        .split_whitespace()
        .nth(2)
        .and_then(|word| word.split('/').next())
        .unwrap_or_default();
    match priority {
        "E" | "F" | "A" => Tone::Bad,
        "W" => Tone::Warn,
        "I" => Tone::Info,
        _ => Tone::Log,
    }
}

/// The phone `key` fell asleep: once it has slept [`PHONE_UNUSED`] with nothing carried to it, it is closed here, and
/// opened again when it wakes.
async fn let_sleep(inner: std::sync::Weak<Inner>, key: String) {
    let mut before = None;
    loop {
        {
            let Some(desk) = inner.upgrade().map(|inner| Desk { inner }) else {
                return;
            };
            let carried = {
                let mut state = desk.state();
                if state.presence.get(&key) != Some(&Presence::Sleeping) {
                    state.asleep.remove(&key);
                    return;
                }
                let opened = state.links.get(&key).and_then(|link| link.opened.as_ref());
                opened.map(Opened::carried)
            };
            if carried.is_some() && carried == before {
                desk.close_unused(|other| other == key).await;
            }
            before = carried;
        }
        tokio::time::sleep(PHONE_UNUSED).await;
    }
}

/// Follow the paired device `key` for as long as the desk lives: a connection to it says whether it is there and awake, and
/// when that ends it is looked for again, soon after it was there and more slowly the longer it is away.
async fn follow(inner: std::sync::Weak<Inner>, key: String) {
    let Some((mut sleeping, mut again, announced)) = inner.upgrade().map(|inner| {
        let sleeping = inner
            .sleeping
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        (
            sleeping,
            inner.reconnect.subscribe(),
            inner.announced.subscribe(),
        )
    }) else {
        return;
    };
    let mut wait = FOLLOW_FIRST;
    loop {
        // While this device sleeps nobody is followed: what the others are is asked again when it wakes.
        if let Some(asleep) = &mut sleeping
            && asleep.wait_for(|asleep| !asleep).await.is_err()
        {
            sleeping = None;
        }
        let Some(desk) = inner.upgrade().map(|inner| Desk { inner }) else {
            return;
        };
        let phone = desk
            .inner
            .phones
            .list()
            .into_iter()
            .find(|phone| phone.key == key);
        let address = phone.and_then(|phone| crate::parse_connect_code(&phone.code).ok());
        let (Some((_, address)), Ok(endpoint)) = (address, desk.endpoint().await) else {
            desk.set_presence(&key, Presence::Offline);
            drop(desk);
            tokio::time::sleep(FOLLOW_LAST).await;
            continue;
        };
        // Only a weak hold while it is there: a connection that lasts must not keep the desk alive.
        drop(desk);
        let mut reached = false;
        let following = presence::follow(&endpoint, address, |asleep| {
            reached = true;
            if let Some(inner) = inner.upgrade() {
                Desk { inner }.set_presence(
                    &key,
                    if asleep {
                        Presence::Sleeping
                    } else {
                        Presence::Online
                    },
                );
            }
        });
        let ended = tokio::select! {
            ended = following => ended,
            // This device went to sleep: the connection is let go, and what was last heard stays until it wakes.
            () = falls_asleep(sleeping.clone()) => continue,
        };
        wait = follow_wait(&ended, reached, wait);
        if ended == PresenceError::Asleep {
            // Each asking wakes it: sooner only when it announces itself again, which a phone does as it wakes, and not for
            // what other devices do.
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = appears(&inner, &key, announced.clone()) => {}
            }
            continue;
        }
        let Some(desk) = inner.upgrade().map(|inner| Desk { inner }) else {
            return;
        };
        desk.set_presence(&key, Presence::Offline);
        drop(desk);
        // Sooner when something changed on this network: the device may have announced itself again.
        again.mark_unchanged();
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = again.changed() => {
                if changed.is_err() {
                    return;
                }
                tokio::time::sleep(FOLLOW_FIRST).await;
            }
        }
    }
}

/// Ends when the device `key`, not announced on this network before, is; never, when nothing listens there any more.
async fn appears(inner: &std::sync::Weak<Inner>, key: &str, mut announced: watch::Receiver<()>) {
    let here = || {
        let desk = inner.upgrade().map(|inner| Desk { inner });
        desk.is_some_and(|desk| match &*desk.looking() {
            Some(Ok(looking)) => looking.found().iter().any(|f| f.key.to_string() == key),
            _ => false,
        })
    };
    announced.mark_unchanged();
    let mut before = here();
    while announced.changed().await.is_ok() {
        let now = here();
        if now && !before {
            return;
        }
        before = now;
    }
    std::future::pending().await
}

/// How long a followed device is left before it is asked again, after following it `ended`: at once when it was there
/// and went away, after `athena_api::presence::ASLEEP_AGAIN` when it said it sleeps, as rarely as it gets when it
/// refuses, and twice as long as the last `wait` each time it does not answer.
fn follow_wait(ended: &PresenceError, reached: bool, wait: Duration) -> Duration {
    match ended {
        PresenceError::Asleep => athena_api::presence::ASLEEP_AGAIN,
        _ if reached => FOLLOW_FIRST,
        PresenceError::Refused => FOLLOW_LAST,
        _ => (wait * 2).min(FOLLOW_LAST),
    }
}

/// Ends when this device goes to sleep; never, when nothing tells whether it does.
async fn falls_asleep(sleeping: Option<watch::Receiver<bool>>) {
    match sleeping {
        Some(mut asleep) => {
            if asleep.wait_for(|asleep| *asleep).await.is_err() {
                std::future::pending::<()>().await;
            }
        }
        None => std::future::pending().await,
    }
}

/// A paired, reachable device can reconnect unless it was disconnected manually, is already
/// opening or open, or is waiting to retry after an error.
fn to_connect(
    phones: &[crate::phones::Phone],
    present: &[String],
    links: &HashMap<String, LinkState>,
    waiting: &HashSet<String>,
) -> Vec<String> {
    phones
        .iter()
        .filter(|phone| phone.paired && phone.auto && present.contains(&phone.key))
        .filter(|phone| !waiting.contains(&phone.key))
        .filter(|phone| {
            links
                .get(&phone.key)
                .is_none_or(|state| matches!(state, LinkState::Off | LinkState::Failed(_)))
        })
        .map(|phone| phone.key.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Arc, Desk, Link, Presence, Run, RunView, watch};
    use super::{
        Duration, FOLLOW_FIRST, FOLLOW_LAST, HashMap, HashSet, LinkState, PresenceError,
        RETRY_FIRST, RETRY_LAST, follow_wait, retry_wait, shell_command, to_connect,
    };
    use crate::phones::Phones;
    use athena_api::{Said, sentence};

    fn a_code() -> String {
        format!(
            "{}@10.0.0.2:4000",
            athena_net::peer_key(athena_net::SecretKey::generate().public())
        )
    }

    #[test]
    fn a_log_line_reads_by_its_priority_and_never_evicts_events() {
        use super::{CONSOLE_LINES, State, Tone, log_tone, push_line, push_log};
        assert_eq!(
            log_tone("12-19 19:10:52.880 E/adbd    ( 2560): gone"),
            Tone::Bad
        );
        assert_eq!(
            log_tone("12-19 19:10:52.880 F/libc(  12): abort"),
            Tone::Bad
        );
        assert_eq!(
            log_tone("12-19 19:10:52.880 W/Settings( 99): slow"),
            Tone::Warn
        );
        assert_eq!(log_tone("12-19 19:10:52.880 I/athena( 1): up"), Tone::Info);
        assert_eq!(log_tone("12-19 19:10:52.880 D/Gralloc4( 5): x"), Tone::Log);
        assert_eq!(log_tone("--------- beginning of main"), Tone::Log);
        let mut state = State::default();
        push_line(&mut state, Tone::Good, Said::Plain("Connected".to_owned()));
        for n in 0..CONSOLE_LINES * 2 {
            push_log(&mut state, format!("12-19 19:10:52.880 I/t( 1): {n}"));
        }
        assert_eq!(state.console.len(), 1);
        assert_eq!(state.console[0].text.to_string(), "Connected");
        assert_eq!(state.log.back().unwrap().tone, Tone::Info);
    }

    #[test]
    fn discovery_refreshes_lan_addresses_but_keeps_manual_dns() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let code = a_code();
        let key = desk.inner.phones.add(&code).unwrap();
        let found = super::Found {
            key: key.parse().unwrap(),
            name: "lab".into(),
            addrs: vec!["127.0.0.1:8080".parse().unwrap()],
        };
        let old = desk.inner.phones.list();
        desk.update_addresses(vec![found.clone()], &old);
        assert_eq!(
            desk.inner.phones.list()[0].code,
            format!("{key}@127.0.0.1:8080")
        );
        let manual = format!("{key}@localhost:4040,[::1]:4040");
        desk.inner.phones.add(&manual).unwrap();
        desk.update_addresses(vec![found.clone()], &old);
        desk.update_addresses(vec![found], &desk.inner.phones.list());
        assert_eq!(desk.inner.phones.list()[0].code, manual);
    }

    /// A device whose log cannot be followed is refused before anything changes: the log shown until then stays.
    #[test]
    fn a_refused_log_source_keeps_the_log_shown() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let key = desk.inner.phones.add(&a_code()).unwrap();
        super::push_log(
            &mut desk.state(),
            "12-19 19:10:52.880 I/t( 1): kept".to_owned(),
        );
        let refused = desk.set_logcat(Some(key)).unwrap_err();
        assert!(refused.to_string().contains("not open"), "{refused}");
        assert_eq!(desk.log().len(), 1);
        desk.set_logcat(None).unwrap();
        assert_eq!(desk.log().len(), 1);
    }

    /// A device's name and picture are its own: asked of it, so only of one that lets this device in and is there.
    /// Nothing is changed here by asking, and nothing is kept to be sent later.
    #[test]
    fn a_device_is_asked_to_change_only_while_it_is_paired_and_there() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let key = desk.inner.phones.add(&a_code()).unwrap();
        let name = desk.phones()[0].phone.name.clone();

        let refused = desk.rename_phone(&key, "Mine").unwrap_err();
        assert!(refused.to_string().contains("not paired"), "{refused}");
        let refused = desk.clear_phone_picture(&key).unwrap_err();
        assert!(refused.to_string().contains("not paired"), "{refused}");

        desk.inner.phones.set_paired(&key, true).unwrap();
        desk.set_presence(&key, Presence::Offline);
        let refused = desk.rename_phone(&key, "Mine").unwrap_err();
        assert!(refused.to_string().contains("not there now"), "{refused}");

        // A name no device can have is refused before anyone is asked.
        desk.set_presence(&key, Presence::Online);
        assert!(desk.rename_phone(&key, "  ").is_err());
        assert!(desk.rename_phone(&key, "two\nlines").is_err());

        assert_eq!(desk.phones()[0].phone.name, name);
        let kept = std::fs::read_to_string(home.path().join("phones.json")).unwrap();
        assert!(!kept.contains("Mine"), "{kept}");
    }

    /// The terminal shows the commands of the device it speaks to, and Clear forgets those only.
    #[test]
    fn each_device_has_its_own_commands() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let first = desk.inner.phones.add(&a_code()).unwrap();
        let second = desk.inner.phones.add(&a_code()).unwrap();
        let ran = |id: u64, key: &str, line: &str, running: bool| Run {
            view: RunView {
                id,
                // Two devices may be called the same: the name is only what is shown.
                phone: "Same name".to_owned(),
                line: line.to_owned(),
                output: Said::default(),
                running,
                code: None,
                cut: false,
                at: 0,
            },
            key: key.to_owned(),
            stop: None,
        };
        let open = || Link {
            state: LinkState::Open {
                serial: String::new(),
                since: 0,
            },
            task: None,
            opened: None,
            failures: 0,
            retry_at: None,
        };
        {
            let mut state = desk.state();
            state.runs.push_back(ran(1, &first, "uname", false));
            state.runs.push_back(ran(2, &second, "ls", false));
            state.runs.push_back(ran(3, &first, "top", true));
            state.links.insert(first.clone(), open());
            state.links.insert(second.clone(), open());
        }
        let lines =
            |desk: &Desk| -> Vec<String> { desk.runs().into_iter().map(|run| run.line).collect() };
        // Nothing chosen: the first open one in the order they are listed. Newest first.
        assert_eq!(desk.target(), Some(first.clone()));
        assert_eq!(lines(&desk), ["top", "uname"]);
        desk.set_target(&second);
        assert_eq!(lines(&desk), ["ls"]);
        assert_eq!(
            desk.runs_for(Some(&first))
                .iter()
                .map(|run| run.line.as_str())
                .collect::<Vec<_>>(),
            ["top", "uname"]
        );
        // Clear forgets what is shown, but what still runs.
        desk.clear_runs();
        assert!(lines(&desk).is_empty());
        desk.set_target(&first);
        assert_eq!(lines(&desk), ["top", "uname"]);
        desk.clear_runs();
        assert_eq!(lines(&desk), ["top"]);
        // The chosen one closed: the terminal speaks to the one that is open.
        desk.state().links.remove(&first);
        assert_eq!(desk.target(), Some(second));
    }

    /// Asleep, a device looks for nothing on its network, and what it has open stays open for when it wakes.
    #[test]
    fn a_sleeping_device_looks_for_nothing_and_closes_nothing() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let key = desk.inner.phones.add(&a_code()).unwrap();
        desk.set_link(
            &key,
            LinkState::Open {
                serial: String::new(),
                since: 0,
            },
        );
        let (sleep, sleeping) = watch::channel(false);
        desk.follow_while_awake(sleeping);
        runtime.block_on(async {
            sleep.send_replace(true);
            tokio::time::sleep(Duration::from_secs(3600)).await;
        });
        assert!(desk.found_here().is_empty());
        assert!(desk.looking().is_none());
        assert!(matches!(
            desk.state().links[&key].state,
            LinkState::Open { .. }
        ));
    }

    /// A server let this device in with `athena grant`: added by its code it is attached, with no numbers to tap. The same
    /// server only heard on the network is not taken at its word.
    #[cfg(feature = "desktop")]
    #[test]
    fn a_server_that_lets_this_device_in_needs_no_numbers_when_its_key_was_given() {
        use athena_api::Capability;
        use athena_core::Principal;
        use athena_net::{Host, Network, Permissions, Reach, SecretKey, bind, listening_port};
        let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
        let loopback = Network {
            listen: Some("127.0.0.1".parse().unwrap()),
            ..Network::from(Reach::Lan)
        };
        let permissions = Permissions::in_memory();
        let (key, code, _host) = runtime.block_on(async {
            let server = bind(SecretKey::generate(), loopback).await.unwrap();
            let port = listening_port(&server).unwrap();
            let key = athena_net::peer_key(server.id()).to_string();
            let code = format!("{key}@127.0.0.1:{port}");
            (key, code, Host::start_shell(server, permissions.clone()))
        });
        for given in [true, false] {
            let home = tempfile::tempdir().unwrap();
            let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
            desk.settings().set("reach", "lan").unwrap();
            permissions
                .pair(
                    Principal::peer(desk.identity().parse().unwrap()),
                    Capability::Shell,
                )
                .unwrap();
            if given {
                desk.add_phone(&code).unwrap();
            } else {
                desk.inner.phones.add_found(&code, "lab").unwrap();
                desk.connect(&key);
            }
            let settled = || {
                let phone = desk.inner.phones.get(&key).unwrap();
                let state = desk.state();
                let open = |link: &Link| matches!(link.state, LinkState::Open { .. });
                let asked = state.pairings.get(&key).is_some_and(|pairing| {
                    matches!(pairing.state, super::PairingState::Choose { .. })
                });
                (
                    phone.paired && state.links.get(&key).is_some_and(open),
                    asked,
                )
            };
            let mut now = settled();
            for _ in 0..200 {
                if now.0 || now.1 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
                now = settled();
            }
            assert_eq!(now, (given, !given));
            if !given {
                // Let in after all (a command of `athena` said so): it opens, and the numbers go.
                desk.inner.phones.set_paired(&key, true).unwrap();
                desk.connect(&key);
                for _ in 0..200 {
                    now = settled();
                    if now.0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                assert_eq!(now, (true, false));
            }
        }
    }

    /// The chosen device went away between the last look at the list and the press of Enter: the line runs nowhere, also
    /// with another device open and taken as the target.
    #[test]
    fn a_line_never_runs_on_another_device_than_the_one_it_was_typed_for() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let chosen = desk.inner.phones.add(&a_code()).unwrap();
        let other = desk.inner.phones.add(&a_code()).unwrap();
        for key in [&chosen, &other] {
            desk.set_link(
                key,
                LinkState::Open {
                    serial: "127.0.0.1:1".to_owned(),
                    since: 0,
                },
            );
        }
        desk.set_target(&chosen);
        desk.set_link(&chosen, LinkState::Off);
        assert_eq!(desk.target(), Some(other.clone()));
        let refused = desk.run(&chosen, "rm -r something").unwrap_err();
        assert!(refused.to_string().contains("is not open"), "{refused}");
        assert!(desk.state().runs.is_empty());
        // The other one takes what is typed for it.
        desk.run(&other, "true").unwrap();
        assert_eq!(desk.state().runs[0].key, other);
    }

    /// A device that sleeps is left for minutes, one that went away is asked at once, and one that does not answer is
    /// asked less and less often, never more rarely than every [`FOLLOW_LAST`].
    #[test]
    fn a_followed_device_is_asked_again_as_its_last_answer_says() {
        let unreachable = PresenceError::Unreachable("no answer in time".into());
        assert_eq!(
            follow_wait(&PresenceError::Asleep, true, FOLLOW_FIRST),
            athena_api::presence::ASLEEP_AGAIN
        );
        assert_eq!(
            follow_wait(&PresenceError::Lost, true, FOLLOW_LAST),
            FOLLOW_FIRST
        );
        assert_eq!(
            follow_wait(&PresenceError::Refused, false, FOLLOW_FIRST),
            FOLLOW_LAST
        );
        let mut wait = FOLLOW_FIRST;
        let mut waits = Vec::new();
        for _ in 0..12 {
            wait = follow_wait(&unreachable, false, wait);
            waits.push(wait);
        }
        assert_eq!(waits[0], FOLLOW_FIRST * 2);
        assert!(waits.windows(2).all(|pair| pair[0] <= pair[1]));
        assert_eq!(waits.last(), Some(&FOLLOW_LAST));
        assert!(athena_api::presence::ASLEEP_AGAIN >= Duration::from_secs(60));
    }

    #[test]
    fn a_remote_shell_without_discovery_reconnects_on_presence_but_respects_disconnect() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let key = desk.inner.phones.add(&a_code()).unwrap();
        desk.inner
            .phones
            .offered(&key, &["shell".to_owned()])
            .unwrap();
        desk.set_presence(&key, Presence::Offline);
        desk.connect_present();
        assert!(!desk.state().links.contains_key(&key));

        // The current-thread runtime starts only in shutdown. Check the actual transition
        // and abort the pending attempt before it can dial.
        desk.set_presence(&key, Presence::Online);
        desk.connect_present();
        assert!(matches!(
            desk.state().links[&key].state,
            LinkState::Opening(_)
        ));
        desk.disconnect(&key);
        desk.set_presence(&key, Presence::Offline);
        desk.set_presence(&key, Presence::Online);
        desk.connect_present();
        assert_eq!(desk.state().links[&key].state, LinkState::Off);
        desk.shutdown();
    }

    #[test]
    fn a_device_that_a_command_forgot_is_let_go_and_not_kept_again() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let home = tempfile::tempdir().unwrap();
        let desk = Desk::open(home.path(), runtime.handle().clone()).unwrap();
        let (gone, stays) = (a_code(), a_code());
        let [gone, stays] = [gone, stays].map(|code| desk.inner.phones.add(&code).unwrap());
        for key in [&gone, &stays] {
            desk.inner
                .phones
                .offered(key, &["shell".to_owned()])
                .unwrap();
            desk.set_presence(key, Presence::Online);
        }
        desk.connect_present();
        desk.set_target(&gone);
        Phones::new(home.path()).forget(&gone).unwrap();
        desk.look().unwrap();
        let known: Vec<String> = desk.phones().into_iter().map(|p| p.phone.key).collect();
        assert_eq!(known, std::slice::from_ref(&stays));
        assert_eq!(
            desk.state().links.keys().collect::<Vec<_>>(),
            [&stays],
            "it is still open"
        );
        assert_eq!(desk.state().target, None);
        // A list that cannot be read is no reason to let go of anything.
        std::fs::write(home.path().join("phones.json"), "[{").unwrap();
        assert!(desk.look().is_err());
        assert!(desk.state().links.contains_key(&stays));
        desk.shutdown();
    }

    /// What the people did decides what the desk does by itself: only a paired phone is connected by itself; one the person
    /// disconnected, or that unpaired this device, stays closed (and the choice is kept); a press on Connect makes it come
    /// back by itself again.
    #[test]
    fn a_paired_phone_comes_back_by_itself_until_the_person_or_the_phone_says_no() {
        let home = tempfile::tempdir().unwrap();
        let phones = Phones::new(home.path());
        let code = format!(
            "{}@10.0.0.2:4000",
            athena_net::peer_key(athena_net::SecretKey::generate().public())
        );
        let key = phones.add(&code).unwrap();
        let present = vec![key.clone()];
        let mut links = HashMap::new();
        let none = HashSet::new();
        // Only added, not paired: never connected by itself.
        assert!(to_connect(&phones.list(), &present, &links, &none).is_empty());
        phones.set_paired(&key, true).unwrap();
        assert_eq!(
            to_connect(&phones.list(), &present, &links, &none),
            vec![key.clone()]
        );
        // Not announced here: nothing to do.
        assert!(to_connect(&phones.list(), &[], &links, &none).is_empty());
        // Opening or open: left alone; failed (unreachable): tried again.
        links.insert(
            key.clone(),
            LinkState::Opening(sentence!("Asking the device")),
        );
        assert!(to_connect(&phones.list(), &present, &links, &none).is_empty());
        links.insert(key.clone(), LinkState::Failed(sentence!("gone")));
        assert_eq!(
            to_connect(&phones.list(), &present, &links, &none),
            vec![key.clone()]
        );
        // But not while it waits after that failure.
        let waiting = HashSet::from([key.clone()]);
        assert!(to_connect(&phones.list(), &present, &links, &waiting).is_empty());
        // Disconnected by the person, or refused by the phone's: kept closed, also after the desk is opened again.
        phones.set_auto(&key, false).unwrap();
        assert!(to_connect(&Phones::new(home.path()).list(), &present, &links, &none).is_empty());
        // Connect pressed again.
        phones.set_auto(&key, true).unwrap();
        assert_eq!(
            to_connect(&phones.list(), &present, &links, &none),
            vec![key]
        );
    }

    /// A phone that keeps failing is asked less and less often, never less than every [`RETRY_LAST`], and the count of
    /// failures can grow without end.
    #[test]
    fn each_failure_in_a_row_doubles_the_wait_up_to_the_longest() {
        assert_eq!(retry_wait(1), RETRY_FIRST);
        assert_eq!(retry_wait(2), RETRY_FIRST * 2);
        assert_eq!(retry_wait(4), RETRY_FIRST * 8);
        let waits: Vec<Duration> = (1..=12).map(retry_wait).collect();
        assert!(waits.windows(2).all(|pair| pair[0] <= pair[1]));
        assert_eq!(waits.last(), Some(&RETRY_LAST));
        for many in [31, 32, 33, 1_000, u32::MAX] {
            assert_eq!(retry_wait(many), RETRY_LAST, "after {many} failures");
        }
        // Counted from the first failure: before any, there is no more to wait than after one.
        assert_eq!(retry_wait(0), RETRY_FIRST);
    }

    #[test]
    fn a_phone_runs_shell_lines_and_adb_shell_lines_and_says_why_not_the_rest() {
        assert_eq!(shell_command("ls /sdcard").as_deref(), Ok("ls /sdcard"));
        assert_eq!(
            shell_command("  adb shell getprop ro.product.model ").as_deref(),
            Ok("getprop ro.product.model")
        );
        // A word that only starts with "adb" is a command of its own.
        assert_eq!(
            shell_command("adbd --version").as_deref(),
            Ok("adbd --version")
        );
        assert!(
            shell_command("adb shell")
                .unwrap_err()
                .to_string()
                .contains("interactive")
        );
        assert!(
            shell_command("adb install app.apk")
                .unwrap_err()
                .to_string()
                .contains("needs adb on a computer")
        );
        assert!(
            shell_command("adb")
                .unwrap_err()
                .to_string()
                .contains("needs adb on a computer")
        );
    }
}
