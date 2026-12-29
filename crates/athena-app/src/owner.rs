//! The one owner of a running Athena on a device: the key, the permissions, and, only while the host is
//! switched on, the network. Interfaces (the command line, a window) drive this; they never open a socket.
//!
//! Switched off, nothing of the network exists: no runtime, no thread, no socket. Switching on builds a small
//! runtime and the endpoint; switching off closes the endpoint and drops the runtime.
use crate::{
    events::{Event, Events, Kind},
    network::Choices,
    profile::Profile,
    settings::Settings,
    still::{Held, Still},
};
use athena_api::Capability;
use athena_api::{Sentence, sentence};
use athena_core::{Lifetime, PeerKey, Principal};
use athena_net::{
    Host, Permissions, SecretKey, Watcher, bind_on,
    discovery::Announcement,
    identity, listening_port, peer_key,
    permissions::{Standing, now},
    tunnel::{self, AdbTarget, LiveAdbPort},
};
use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

/// Where the port the host listened on is kept between starts.
const PORT_SETTING: &str = "host.port";
/// How often, and how far apart, a host started again looks whether the port it had is free (two seconds in all).
const PORT_TRIES: u32 = 40;
const PORT_WAIT: std::time::Duration = std::time::Duration::from_millis(50);
/// The host was turned off on purpose (the emergency switch): it stays off, even when the app starts, until turned on again.
/// Until then the host is on whenever Athena runs.
pub const HOST_OFF: &str = "host.off";

struct Running {
    runtime: tokio::runtime::Runtime,
    host: Host,
    port: Option<u16>,
    /// The one address the endpoint listens on, when its person chose one; what is announced is then that address alone.
    listen: Option<IpAddr>,
    /// This device announced on its network, so that devices there find it without a connect code; `None` when its person
    /// chose not to be found, or where the network refused it (the host still works with a code).
    announcement: Option<Announcement>,
}

impl Running {
    /// Where it can be dialled on the networks this device is on now: at none of the addresses that only the internet has.
    fn addrs(&self) -> Vec<std::net::SocketAddr> {
        let here = athena_net::local_addresses();
        let mut addrs: Vec<_> = self.host.endpoint().addr().ip_addrs().copied().collect();
        addrs.retain(|address| here.contains(&address.ip()));
        addrs
    }

    /// See [`Owner::rest`].
    fn rest(&self, resting: bool) {
        let endpoint = self.host.endpoint().clone();
        self.runtime
            .spawn(async move { endpoint.rest(resting).await });
    }
}

pub struct Owner {
    home: PathBuf,
    /// Replaced only by [`Owner::reset_identity`], while the host is off.
    key: Mutex<SecretKey>,
    permissions: Permissions,
    /// Shared with what else in this process keeps state in the same folder (a phone's desk), so that there is one copy.
    settings: Arc<Settings>,
    events: Events,
    adb: Arc<LiveAdbPort>,
    /// A computer's owner: a paired device runs commands here, rather than reaching an ADB.
    #[cfg(feature = "desktop")]
    computer: bool,
    running: Mutex<Option<Running>>,
    /// This device sleeps, as the system last said: told to the paired devices while the host runs.
    asleep: tokio::sync::watch::Sender<bool>,
    /// Not announced for now, whatever its person chose (see [`Owner::rest`]).
    resting: AtomicBool,
    /// What the system did to this process behind its back while the host ran; see [`crate::still`].
    still: Arc<Still>,
}

impl Owner {
    /// The owner kept in `directory`: its key (made once) and its permissions.
    pub fn open(directory: &Path) -> Result<Self, Sentence> {
        athena_net::store::sweep(directory);
        let key = identity::load(directory).map_err(Sentence::quoted)?;
        let permissions = Permissions::open(directory).map_err(Sentence::quoted)?;
        let settings = Arc::new(Settings::open(directory)?);
        let events = Events::open(directory);
        Ok(Self {
            home: directory.to_owned(),
            key: Mutex::new(key),
            permissions,
            settings,
            events,
            adb: Arc::new(LiveAdbPort::default()),
            #[cfg(feature = "desktop")]
            computer: false,
            running: Mutex::new(None),
            asleep: tokio::sync::watch::channel(false).0,
            resting: AtomicBool::new(false),
            still: Arc::default(),
        })
    }

    /// The owner of a computer kept in `directory`: its host lets a paired device run commands as the person signed in here
    /// ([`Host::start_shell`]), as `ssh` does.
    #[cfg(feature = "desktop")]
    pub fn open_computer(directory: &Path) -> Result<Self, Sentence> {
        let mut owner = Owner::open(directory)?;
        owner.computer = true;
        Ok(owner)
    }

    /// The endpoint the host listens on, while it runs: what else in this process dials from, so that this device is one
    /// endpoint to the network and its relay (two with one key would push each other out there).
    pub fn endpoint(&self) -> Option<athena_net::Endpoint> {
        self.running().as_ref().map(|r| r.host.endpoint().clone())
    }

    pub fn identity(&self) -> PeerKey {
        peer_key(self.key().public())
    }

    fn key(&self) -> SecretKey {
        self.key.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The folder this owner keeps its state in.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Make this device a new one, because its person asked: the host is stopped, a new key replaces the old (kept once
    /// beside it), and every computer must allow this device again. Whether the host was running, for the caller to start
    /// it again with the new key.
    pub fn reset_identity(&self) -> Result<bool, Sentence> {
        let was_running = self.is_running();
        self.stop();
        identity::reset(&self.home).map_err(Sentence::quoted)?;
        self.identity_replaced()?;
        Ok(was_running)
    }

    /// The key kept now is another one: it is this device's from here on. Whether the host was running, and is not any more.
    pub fn identity_replaced(&self) -> Result<bool, Sentence> {
        let was_running = self.is_running();
        self.stop();
        let key = identity::load(&self.home).map_err(Sentence::quoted)?;
        *self.key.lock().unwrap_or_else(|e| e.into_inner()) = key;
        Ok(was_running)
    }

    pub fn permissions(&self) -> &Permissions {
        &self.permissions
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The settings, for another part of this process that keeps state in the same folder.
    pub fn shared_settings(&self) -> Arc<Settings> {
        self.settings.clone()
    }

    /// What the apps did through the privileged service, and what went wrong for them.
    pub fn events(&self) -> &Events {
        &self.events
    }

    /// Both Access and the system overlay resolve the same pending question.
    /// Do not log a stale click, a failed save or a passive lack of permission.
    pub fn answer_app(
        &self,
        principal: &Principal,
        grant: Option<Lifetime>,
    ) -> Result<bool, Sentence> {
        let Some(who) = principal.app_id() else {
            return Ok(false);
        };
        if !self
            .permissions
            .answer_app(principal, grant)
            .map_err(Sentence::quoted)?
        {
            return Ok(false);
        }
        let kind = if grant.is_some() {
            Kind::Granted
        } else {
            Kind::DeniedByUser
        };
        self.events.record(now(), &who, kind, "");
        self.permissions.touch();
        Ok(true)
    }

    /// Pair each historical event with whether it is still awaiting a decision.
    /// The live queue is authoritative even before an asynchronous broker report,
    /// and after clearing the history. Persisted requests never stay pending by themselves.
    pub fn app_activity(&self) -> Vec<(Event, bool)> {
        let mut rows: Vec<_> = self.events.list().into_iter().map(|e| (e, false)).collect();
        for request in self.permissions.requests() {
            let Some(who) = request.principal.app_id() else {
                continue;
            };
            if let Some((_, waiting)) = rows
                .iter_mut()
                .find(|(e, _)| e.who == who && e.kind == Kind::Ask && e.at >= request.at)
            {
                *waiting = true;
            } else {
                rows.push((
                    Event {
                        who,
                        at: request.at,
                        kind: Kind::Ask,
                        detail: String::new(),
                        count: 1,
                    },
                    true,
                ));
            }
        }
        rows.sort_by_key(|(e, _)| std::cmp::Reverse(e.at));
        rows
    }

    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_running(&self) -> bool {
        self.running().is_some()
    }

    /// Whether the person turned the host off on purpose; it is then not switched on by itself.
    pub fn turned_off(&self) -> bool {
        self.settings.flag(HOST_OFF, false)
    }

    /// Keep that the person turned the host off (`true`) or on again.
    pub fn set_turned_off(&self, off: bool) -> Result<(), Sentence> {
        self.settings.set_flag(HOST_OFF, off)
    }

    /// Whether this device sleeps, for whoever does less while it does (the list of paired devices, see
    /// [`crate::desk::Desk::follow_while_awake`]).
    pub fn sleeping(&self) -> tokio::sync::watch::Receiver<bool> {
        self.asleep.subscribe()
    }

    /// The system says this device sleeps now, or woke: the paired devices that follow it are told while the host runs, and
    /// from its next start otherwise.
    pub fn set_asleep(&self, asleep: bool) {
        self.asleep.send_replace(asleep);
        if let Some(running) = self.running().as_ref() {
            running.host.set_asleep(asleep);
        }
    }

    /// Do on the network only what being reached needs while `resting`: this device is not announced there, and its public
    /// address is not looked for every half minute. For a phone that sleeps, which hears no multicast and is reached through
    /// its relay: either of them only wakes it.
    pub fn rest(&self, resting: bool) {
        if self.resting.swap(resting, Ordering::Relaxed) == resting {
            return;
        }
        if let Some(running) = self.running().as_ref() {
            running.rest(resting);
        }
        self.announce_again();
    }

    /// The times the system held this process still while the host ran, since this process started, when it did: the
    /// host was not reachable then, whatever it showed.
    pub fn held_still(&self) -> Option<Held> {
        self.still.seen()
    }

    /// Where this host can be dialled on this network, while it runs.
    pub fn endpoints(&self) -> Vec<std::net::SocketAddr> {
        self.running()
            .as_ref()
            .map(Running::addrs)
            .unwrap_or_default()
    }

    /// What another device is given to reach this one (see [`crate::connect_code`]), while the host runs.
    pub fn connect_code(&self) -> Option<String> {
        let addrs = self.running().as_ref().map(Running::addrs)?;
        Some(crate::connect_code(&self.identity(), &addrs))
    }

    /// Tell the tunnel where this device's own ADB daemon listens now (loopback only), or that it does not.
    pub fn set_adb_port(&self, port: Option<u16>) {
        self.adb.set(port);
    }

    /// How the tunnel looks for that port itself, when it was told none or the one it was told is gone. It blocks.
    pub fn set_adb_finder(&self, finder: fn() -> Option<u16>) {
        self.adb.set_finder(finder);
    }

    /// The key this device's `adbd` trusts, so that the tunnel speaks ADB for the devices the person allowed; `None` passes
    /// their bytes to `adbd` as they are.
    pub fn set_adb_key(&self, key: Option<Arc<athena_adb::AdbKey>>) {
        self.adb.set_key(key);
    }

    /// Where this device's own `adbd` listens and the key it trusts, when this app has paired with it. The port is looked
    /// for if it is not known.
    pub async fn own_adb(&self) -> Option<(std::net::SocketAddr, Arc<athena_adb::AdbKey>)> {
        let key = self.adb.key()?;
        Some((tunnel::listening(self.adb.clone()).await?, key))
    }

    pub fn adb_port(&self) -> Option<u16> {
        self.adb.address().map(|a| a.port())
    }

    /// Open the endpoint as this device's person chose (see [`Choices`]) and start serving. Already running is not an
    /// error. A choice that cannot be kept opens nothing.
    pub fn start(&self) -> Result<(), Sentence> {
        let mut running = self.running();
        // A service worker may have checked this before a concurrent manual stop.
        // Stop records the choice before taking this same lock to close the host.
        if self.turned_off() {
            return Err(sentence!("Host was turned off"));
        }
        if running.is_some() {
            return Ok(());
        }
        let network = Choices::read(&self.settings)?.network()?;
        let anywhere = network.reach == athena_net::Reach::Internet;
        let listen = network.listen;
        // One worker: a second one is woken for every packet to share work that one does easily, which only costs
        // wakeups on an idle device.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .thread_name("athena-net")
            .build()
            .map_err(|e| sentence!("could not start the network runtime: {reason}", reason = e))?;
        // The port of the last start, so that a connect code a computer kept still reaches this device.
        let kept = self
            .settings
            .get(PORT_SETTING)
            .and_then(|port| port.parse().ok())
            .unwrap_or(0);
        let endpoint = runtime
            .block_on(bind_on(self.key(), network, kept))
            .map_err(|error| match listen {
                Some(address) => sentence!("Nothing was opened: this device cannot listen on {address} now ({reason}). Choose where it listens \
                     under Network.", address = address, reason = error),
                None => error.into(),
            })?;
        let port = listening_port(&endpoint);
        if let Some(port) = port
            && port != kept
        {
            // Not kept, the next start takes another free port: computers then need the new connect code once.
            let _ = self.settings.set(PORT_SETTING, &port.to_string());
        }
        // Its addresses are others on another network: whoever shows them reads them again.
        let (mut addresses, shown) = (endpoint.watch_addr(), self.permissions.clone());
        runtime.spawn(async move {
            while addresses.updated().await.is_ok() {
                shown.touch();
            }
        });
        let _inside = runtime.enter();
        let target: Arc<dyn AdbTarget> = self.adb.clone();
        #[cfg(feature = "desktop")]
        let host = if self.computer {
            Host::start_shell(endpoint, self.permissions.clone())
        } else {
            Host::start(endpoint, self.permissions.clone(), Some(target))
        };
        #[cfg(not(feature = "desktop"))]
        let host = Host::start(endpoint, self.permissions.clone(), Some(target));
        drop(_inside);
        // Only a phone's system does that. Dropped with the runtime, when the host stops.
        if cfg!(target_os = "android") {
            runtime.spawn(crate::still::watch(self.still.clone()));
        }
        host.set_asleep(*self.asleep.borrow());
        // Paired from where it is reached: anywhere, or on its own network only.
        host.pair_from_anywhere(anywhere);
        let running = running.insert(Running {
            runtime,
            host,
            port,
            listen,
            announcement: port.and_then(|port| self.announce(port, listen)),
        });
        if self.resting.load(Ordering::Relaxed) {
            running.rest(true);
        }
        Ok(())
    }

    /// Keep `choices` and make the running host match them. Being found starts or stops by itself. Anything else needs
    /// another endpoint, so a running host is started again: open sessions end, and the paired devices come back to it.
    /// Whether a running host was started again.
    ///
    /// `moved` is called each time the endpoint this device goes out from became another, for whoever else in this process
    /// goes out from it: once the old one is closed (its port is free only when they drop it, and the new endpoint takes
    /// the same one, so that the connect codes other devices keep still name this device), and once the new one stands.
    ///
    /// A host that cannot be started as chosen (an address this device no longer has) is put back as it was, with the
    /// choices before, and the error says why; `moved` is called for the endpoint put back as for any other.
    pub fn set_network(&self, choices: &Choices, moved: impl Fn()) -> Result<bool, Sentence> {
        let before = Choices::read(&self.settings).ok();
        choices.save(&self.settings)?;
        let network = choices.network().ok();
        if before.as_ref().and_then(|b| b.network().ok()) == network {
            self.announce_again();
            return Ok(false);
        }
        if !self.is_running() {
            moved();
            return Ok(false);
        }
        self.stop();
        moved();
        self.wait_for_port(network.and_then(|n| n.listen));
        let started = self.start();
        if started.is_err()
            && let Some(before) = before
            && before.save(&self.settings).is_ok()
        {
            let _ = self.start();
        }
        moved();
        started.map(|()| true)
    }

    /// Wait, briefly, until the port the host last listened on can be had at `listen` (every address when none): an
    /// endpoint that was just closed lets go of its sockets a moment later, and a host started before that would take
    /// another port. Past the wait the host starts anyway, on whatever port is free.
    fn wait_for_port(&self, listen: Option<IpAddr>) {
        let Some(port) = self
            .settings
            .get(PORT_SETTING)
            .and_then(|port| port.parse::<u16>().ok())
        else {
            return;
        };
        let address = std::net::SocketAddr::new(
            listen.unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)),
            port,
        );
        for _ in 0..PORT_TRIES {
            if std::net::UdpSocket::bind(address).is_ok() {
                return;
            }
            std::thread::sleep(PORT_WAIT);
        }
    }

    /// The name this device shows another, as it said it last (see [`Permissions::set_own_card`]), else its profile's.
    fn shown_name(&self) -> String {
        self.permissions
            .own_card()
            .map(|card| card.name)
            .unwrap_or_else(|| Profile::load(&self.home).name)
    }

    /// Announce this device on its network, unless its person chose not to be found there.
    fn announce(&self, port: u16, listen: Option<IpAddr>) -> Option<Announcement> {
        // A choice that cannot be read is not announced: the person may have said no.
        if self.resting.load(Ordering::Relaxed)
            || !Choices::read(&self.settings).is_ok_and(|choices| choices.discoverable)
        {
            return None;
        }
        match Announcement::start(&self.identity(), &self.shown_name(), port, listen) {
            Ok(announcement) => Some(announcement),
            Err(error) => {
                tracing::warn!("{error}");
                None
            }
        }
    }

    /// Let a device this one lets in change this device's name and picture (`athena_net::card_change`): kept in its
    /// profile, said in every answer from then on, and announced under the new name. `told` hears what was changed and by
    /// whom, to show this device's person.
    pub fn accept_card_changes(self: &Arc<Self>, told: impl Fn(String) + Send + Sync + 'static) {
        let owner = Arc::downgrade(self);
        self.permissions
            .keep_changes_with(move |permissions, who, change| {
                let owner = owner
                    .upgrade()
                    .ok_or(sentence!("this device is stopping"))?;
                let kept = crate::profile::keep_change(&owner.home, permissions, who, change)?;
                if kept.renamed {
                    owner.announce_again();
                }
                // Whatever shows this device's own name and picture reads them again.
                permissions.touch();
                told(kept.words);
                Ok(())
            });
    }

    /// Announce again, while the host runs: the name it shows changed, or whether it is to be found at all.
    pub fn announce_again(&self) {
        let mut running = self.running();
        if let Some(running) = running.as_mut() {
            // The old one says goodbye first, so that nobody sees the device twice.
            running.announcement = None;
            let listen = running.listen;
            running.announcement = running.port.and_then(|port| self.announce(port, listen));
        }
    }

    /// Whether this device is announced on its network now.
    pub fn announced(&self) -> bool {
        self.running()
            .as_ref()
            .is_some_and(|running| running.announcement.is_some())
    }

    /// Close the endpoint, end every session and drop the runtime, so nothing of the network is left.
    pub fn stop(&self) {
        let Some(Running {
            runtime,
            host,
            announcement,
            ..
        }) = self.running().take()
        else {
            return;
        };
        drop(announcement);
        runtime.block_on(host.close());
        runtime.shutdown_background();
    }
    /// [`admit_app`] on this owner's permissions.
    pub fn admit_app(&self, user: u32, package: &str, cert: &str) -> bool {
        admit_app(&self.permissions, user, package, cert)
    }

    /// [`app_state`] on this owner's permissions.
    pub fn app_state(&self, user: u32, package: &str, cert: &str) -> AppState {
        app_state(&self.permissions, user, package, cert)
    }

    /// Block this thread until the permissions have changed since the generation `seen` (at once when they already have), and
    /// give the generation now. No timer: the thread sleeps until a change is made. `None` before the first change reads as 0.
    // The guard `borrow` returns must end before `changes` does, which a tail expression would not allow.
    #[allow(clippy::let_and_return)]
    pub fn wait_change(&self, seen: u64) -> u64 {
        let mut changes = self.permissions.subscribe();
        if *changes.borrow_and_update() != seen {
            return *changes.borrow();
        }
        match tokio::runtime::Builder::new_current_thread().build() {
            Ok(runtime) => {
                let _ = runtime.block_on(changes.changed());
                let generation = *changes.borrow();
                generation
            }
            // No runtime to wait with: wait long rather than make the caller spin.
            Err(_) => {
                std::thread::sleep(std::time::Duration::from_secs(30));
                seen
            }
        }
    }
}

/// Whether the app the system named as `package`, installed for Android `user` and signed with the certificate whose SHA-256
/// is `cert` (64 hexadecimal characters), may call this device's privileged service now. The caller is whatever the system's
/// Binder said, never what the app claims. False means not authorized now, not a user decision.
/// A valid caller without a grant waits for an answer. Invalid identities cannot request access.
pub fn admit_app(permissions: &Permissions, user: u32, package: &str, cert: &str) -> bool {
    match Principal::from_app_id(&format!("{user}:{package}:{cert}")) {
        Ok(principal) => permissions.admit(&principal, Capability::LocalApi),
        Err(_) => false,
    }
}

/// Where an app stands with the privileged service, asked without leaving a request behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppState {
    /// Allowed, for this many more seconds, or until revoked when `None`.
    Allowed(Option<u64>),
    /// Waiting for an explicit answer. Access is not granted yet.
    Asking,
    /// No grant. Nothing has been asked, the request was cancelled or the grant expired.
    NotAllowed,
    /// The user explicitly answered Deny.
    Refused,
}

/// Where the app named as in [`admit_app`] stands now. Nothing is recorded: this is for a caller that is already attached and
/// asks again, and for the one that waits for a person to answer.
pub fn app_state(permissions: &Permissions, user: u32, package: &str, cert: &str) -> AppState {
    match app_standing(permissions, user, package, cert) {
        Standing::Allowed(Lifetime::Always) => AppState::Allowed(None),
        Standing::Allowed(Lifetime::Until { unix }) => {
            AppState::Allowed(Some(unix.saturating_sub(now())))
        }
        Standing::Asking => AppState::Asking,
        Standing::NotAllowed => AppState::NotAllowed,
        Standing::Refused => AppState::Refused,
    }
}

/// Absolute deadline for Binder clients. Never rebuild a deadline from a second clock reading.
pub fn app_standing(permissions: &Permissions, user: u32, package: &str, cert: &str) -> Standing {
    match Principal::from_app_id(&format!("{user}:{package}:{cert}")) {
        Ok(principal) => permissions.standing(&principal, Capability::LocalApi),
        Err(_) => Standing::NotAllowed,
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CERT: &str = "0101010101010101010101010101010101010101010101010101010101010101";

    fn owner() -> (tempfile::TempDir, Owner) {
        let dir = tempfile::tempdir().unwrap();
        let owner = Owner::open(dir.path()).unwrap();
        (dir, owner)
    }

    #[test]
    fn an_app_is_refused_and_asked_about_until_a_person_allows_it_and_only_for_its_own_signature() {
        let (_dir, owner) = owner();
        assert!(!owner.admit_app(0, "dev.example.tool", CERT));
        let asked = owner.permissions().requests();
        assert_eq!(asked.len(), 1);
        let app = asked[0].principal.clone();
        owner
            .permissions()
            .grant(app, Capability::LocalApi, Lifetime::Always)
            .unwrap();
        assert!(owner.admit_app(0, "dev.example.tool", CERT));
        // The same package signed by someone else, or in another Android user, inherits nothing.
        let other_cert = "02".repeat(32);
        assert!(!owner.admit_app(0, "dev.example.tool", &other_cert));
        assert!(!owner.admit_app(10, "dev.example.tool", CERT));
    }

    #[test]
    fn a_delayed_service_resume_cannot_reopen_after_manual_stop() {
        use std::{sync::Barrier, thread};

        let (_dir, owner) = owner();
        Choices {
            mode: crate::network::Mode::Lan,
            relay: None,
            listen: Some(std::net::Ipv4Addr::LOCALHOST.into()),
            discoverable: false,
        }
        .save(owner.settings())
        .unwrap();
        owner.start().unwrap();
        let checked = Barrier::new(2);
        let stopped = Barrier::new(2);
        thread::scope(|scope| {
            let resume = scope.spawn(|| {
                let enabled = !owner.turned_off();
                checked.wait();
                stopped.wait();
                assert!(enabled);
                owner.start()
            });
            checked.wait();
            let saved = owner.set_turned_off(true);
            owner.stop();
            stopped.wait();
            saved.unwrap();
            let result = resume.join().unwrap();
            assert!(!owner.is_running(), "late resume reopened the host");
            assert!(result.is_err());
        });
        owner.set_turned_off(false).unwrap();
        owner.start().unwrap();
        assert!(owner.is_running());
    }

    #[test]
    fn a_network_that_cannot_be_had_leaves_the_host_as_it_was_and_another_keeps_its_port() {
        use crate::network::Mode;
        let (_dir, owner) = owner();
        // Not announced: the test opens sockets on this machine only.
        let here = Choices {
            mode: Mode::Lan,
            relay: None,
            listen: Some("127.0.0.1".parse().unwrap()),
            discoverable: false,
        };
        here.save(owner.settings()).unwrap();
        owner.start().unwrap();
        let port = |owner: &Owner| owner.running().as_ref().and_then(|running| running.port);
        let kept = port(&owner);
        assert!(kept.is_some());
        assert!(!owner.announced());
        let moved = std::cell::Cell::new(0);
        let count = || moved.set(moved.get() + 1);

        // TEST-NET-1 is nobody's address: nothing can listen there.
        let elsewhere = Choices {
            listen: Some("192.0.2.1".parse().unwrap()),
            ..here.clone()
        };
        let refused = owner.set_network(&elsewhere, count).unwrap_err();
        assert!(refused.to_string().contains("192.0.2.1"), "{refused}");
        assert!(owner.is_running(), "the host is back as it was");
        assert_eq!(Choices::read(owner.settings()).unwrap(), here);
        assert_eq!(port(&owner), kept);
        // Whoever goes out from the endpoint was told when the old one closed and when the one put back stood.
        assert_eq!(moved.get(), 2);

        // Another address is another endpoint, on the port the connect codes name.
        let everywhere = Choices {
            listen: None,
            ..here.clone()
        };
        assert_eq!(owner.set_network(&everywhere, count), Ok(true));
        assert_eq!(port(&owner), kept);
        assert_eq!(moved.get(), 4);
        // The same choice again changes nothing and restarts nothing.
        assert_eq!(owner.set_network(&everywhere, count), Ok(false));
        assert_eq!(moved.get(), 4);

        // With the host off, the choice is kept for its next start, and what goes out is told at once.
        owner.stop();
        assert_eq!(owner.set_network(&here, count), Ok(false));
        assert!(!owner.is_running());
        assert_eq!(moved.get(), 5);
        assert_eq!(Choices::read(owner.settings()).unwrap(), here);
    }

    #[test]
    fn what_the_system_cannot_name_properly_is_refused_without_a_question_for_the_person() {
        let (_dir, owner) = owner();
        for (package, cert) in [
            ("", CERT),
            ("dev.example tool", CERT),
            ("dev.example.tool", "not hex"),
            ("dev.example.tool", &CERT[..62]),
        ] {
            assert!(!owner.admit_app(0, package, cert), "{package:?} {cert:?}");
        }
        assert!(owner.permissions().requests().is_empty());
    }

    #[test]
    fn allowing_a_computer_never_lets_an_app_of_the_same_text_in() {
        let (_dir, owner) = owner();
        owner
            .permissions()
            .grant(
                Principal::peer(PeerKey::from_bytes([1; 32])),
                Capability::AdbTunnel,
                Lifetime::Always,
            )
            .unwrap();
        assert!(!owner.admit_app(0, "dev.example.tool", CERT));
    }

    #[test]
    fn pending_permission_has_no_negative_event_and_a_single_terminal_answer() {
        let (_dir, owner) = owner();
        assert!(!owner.admit_app(0, "dev.example.tool", CERT));
        let app = owner.permissions().requests()[0].principal.clone();
        let who = app.app_id().unwrap();
        assert_eq!(
            owner
                .app_activity()
                .iter()
                .filter(|(_, pending)| *pending)
                .count(),
            1
        );
        owner.events().record(now(), &who, Kind::Ask, "shizuku");
        assert!(!owner.admit_app(0, "dev.example.tool", CERT));
        assert!(matches!(
            owner.app_activity().as_slice(),
            [(
                Event {
                    kind: Kind::Ask,
                    ..
                },
                true
            )]
        ));
        assert!(owner.answer_app(&app, Some(Lifetime::Always)).unwrap());
        assert!(!owner.answer_app(&app, None).unwrap());
        assert!(matches!(
            owner.app_activity().as_slice(),
            [
                (
                    Event {
                        kind: Kind::Granted,
                        ..
                    },
                    false
                ),
                (
                    Event {
                        kind: Kind::Ask,
                        ..
                    },
                    false
                )
            ]
        ));
        owner.permissions().revoke_principal(&app).unwrap();
        assert!(!owner.admit_app(0, "dev.example.tool", CERT));
        owner.events().record(now(), &who, Kind::Ask, "shizuku");
        assert!(owner.answer_app(&app, None).unwrap());
        assert!(!owner.answer_app(&app, None).unwrap());
        assert_eq!(
            owner
                .app_activity()
                .iter()
                .filter(|(e, _)| e.kind == Kind::DeniedByUser)
                .count(),
            1
        );
        assert!(!owner.app_activity().iter().any(|(_, pending)| *pending));
        assert_eq!(Kind::from_id("refused"), Some(Kind::Blocked));
    }

    #[test]
    fn where_an_app_stands_is_read_without_leaving_a_request_and_follows_the_person() {
        let (_dir, owner) = owner();
        // A missing grant is not the person's answer.
        assert_eq!(
            owner.app_state(0, "dev.example.tool", CERT),
            AppState::NotAllowed
        );
        assert!(owner.permissions().requests().is_empty());
        // While waiting no operation is authorized and no final result exists.
        assert!(!owner.admit_app(0, "dev.example.tool", CERT));
        assert_eq!(
            owner.app_state(0, "dev.example.tool", CERT),
            AppState::Asking
        );
        // An explicit negative answer is distinct from a missing grant.
        let app = owner.permissions().requests()[0].principal.clone();
        assert!(owner.answer_app(&app, None).unwrap());
        assert_eq!(
            owner.app_state(0, "dev.example.tool", CERT),
            AppState::Refused
        );
        // The person allows for an hour, then for ever.
        let now = athena_net::permissions::now();
        owner
            .permissions()
            .grant(
                app.clone(),
                Capability::LocalApi,
                Lifetime::from_now(now, 3600),
            )
            .unwrap();
        assert_eq!(
            app_standing(owner.permissions(), 0, "dev.example.tool", CERT),
            Standing::Allowed(Lifetime::Until { unix: now + 3600 })
        );
        assert_eq!(
            app_standing(owner.permissions(), 0, "dev.example.tool", &"ab".repeat(32)),
            Standing::NotAllowed
        );
        match owner.app_state(0, "dev.example.tool", CERT) {
            AppState::Allowed(Some(left)) => assert!((3590..=3600).contains(&left)),
            other => panic!("{other:?}"),
        }
        owner
            .permissions()
            .grant(app, Capability::LocalApi, Lifetime::Always)
            .unwrap();
        assert_eq!(
            owner.app_state(0, "dev.example.tool", CERT),
            AppState::Allowed(None)
        );
    }

    #[test]
    fn waiting_for_a_change_returns_at_once_when_one_was_missed_and_otherwise_sleeps_until_one_is_made()
     {
        let (_dir, owner) = owner();
        let owner = Arc::new(owner);
        let seen = owner.wait_change(u64::MAX);
        // `u64::MAX` is not the generation, so the call reports the current one without waiting.
        assert_ne!(seen, u64::MAX);
        let waiter = {
            let owner = owner.clone();
            std::thread::spawn(move || owner.wait_change(seen))
        };
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!waiter.is_finished(), "it must sleep while nothing changes");
        owner.permissions().touch();
        let woke = waiter.join().unwrap();
        assert_ne!(woke, seen);
    }
}
