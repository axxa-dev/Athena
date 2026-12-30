//! The grant table shared by everything in one process, kept on disk, and able to tell a live
//! session the moment its grant changes.
//!
//! The rights to named services are beside it, in files of their own (`services`, `app_links`).
//!
//! Every change is written to disk atomically *before* it takes effect in memory, so a failed
//! write leaves both as they were and a crash never leaves a half-written table.
use crate::cards::Cards;
use crate::store;
use athena_api::Sentence;
use athena_api::{Capability, Card};
use athena_api::{says, sentence};
use athena_core::{
    AppLinkError, AppLinkTable, AuditEntry, AuditLog, Decision, Grant, GrantTable, Lifetime,
    Outcome, Principal, ServiceError, ServiceTable, TableError,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

mod app_links;
mod services;
pub use app_links::FILE as APP_LINKS_FILE;
pub use services::FILE as SERVICES_FILE;

/// The file's name in the state directory.
pub const FILE: &str = "grants.json";
const AUDIT_CAPACITY: usize = 256;

#[derive(Debug)]
pub enum PermissionError {
    Table(TableError),
    Services(ServiceError),
    AppLinks(AppLinkError),
    Save(std::io::Error),
}
says!(PermissionError {
    Self::Table(error) => error.sentence(),
    Self::Services(error) => error.sentence(),
    Self::AppLinks(error) => error.sentence(),
    Self::Save(error) => sentence!("the permissions could not be saved: {reason}", reason = error),
});
impl From<TableError> for PermissionError {
    fn from(error: TableError) -> Self {
        Self::Table(error)
    }
}
impl From<ServiceError> for PermissionError {
    fn from(error: ServiceError) -> Self {
        Self::Services(error)
    }
}
impl From<AppLinkError> for PermissionError {
    fn from(error: AppLinkError) -> Self {
        Self::AppLinks(error)
    }
}
impl From<std::io::Error> for PermissionError {
    fn from(error: std::io::Error) -> Self {
        Self::Save(error)
    }
}

/// Maximum pending callers per audience. A caller has at most one place.
pub const MAX_REQUESTS: usize = 8;

/// One snapshot of the decision and its exact deadline. Never infer "always" from a missing deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Allowed(Lifetime),
    Asking,
    /// No current grant, no pending question and no explicit negative answer.
    NotAllowed,
    /// The person actually pressed Deny on a pending application request.
    Refused,
}

/// An outstanding request. No privileged operation is authorized while waiting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub principal: Principal,
    pub capability: Capability,
    pub at: u64,
}

/// The most pairings shown at once for a person to compare. A device asking to pair while this many are open is turned away.
pub const MAX_PAIRINGS: usize = 4;

/// A pairing a person is asked to complete: the five numbers this screen shows, in its order, for the device whose key the
/// connection proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingRequest {
    pub principal: Principal,
    pub numbers: Vec<u8>,
    pub at: u64,
}

struct Pairing {
    request: PairingRequest,
    /// Where the sequence the person tapped goes (none: they cancelled); taken when they answer.
    answer: Option<tokio::sync::oneshot::Sender<Option<Vec<u8>>>>,
}

struct State {
    table: GrantTable,
    services: ServiceTable,
    app_links: AppLinkTable,
    audit: AuditLog,
    requests: VecDeque<Request>,
    // Delivery state, not authorization. Cleared on a new question for this
    // exact installation; never persisted as a permanent ban.
    denied_apps: VecDeque<Principal>,
    pairings: Vec<Pairing>,
    generation: u64,
}

impl State {
    /// A remote device is asked about by the key its handshake proved, an app by the identity the system's Binder gave: neither
    /// is a claim the caller makes. `true` when the list changed: asking again while already the newest request changes
    /// nothing, so a caller that keeps knocking cannot keep waking the screen. Each kind of party holds at most
    /// [`MAX_REQUESTS`] places, so that one kind cannot push the other's questions out.
    fn note_request(&mut self, principal: &Principal, capability: Capability, at: u64) -> bool {
        if principal.audience() != capability.audience() {
            return false;
        }
        if capability == Capability::LocalApi {
            self.denied_apps.retain(|p| p != principal);
        }
        if self
            .requests
            .back()
            .is_some_and(|r| &r.principal == principal)
        {
            return false;
        }
        self.requests.retain(|r| &r.principal != principal);
        let audience = principal.audience();
        let same = |r: &Request| r.principal.audience() == audience;
        if self.requests.iter().filter(|r| same(r)).count() == MAX_REQUESTS
            && let Some(oldest) = self.requests.iter().position(same)
        {
            self.requests.remove(oldest);
        }
        self.requests.push_back(Request {
            principal: principal.clone(),
            capability,
            at,
        });
        true
    }
}

/// What a device this one lets in asked it to become (see [`crate::card_change`]): its bounds were checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnChange {
    Name(String),
    /// [`athena_api::card::KEPT_BYTES`] of straight RGBA, or no picture.
    Picture(Option<Vec<u8>>),
}

/// Keeps an [`OwnChange`] where this device keeps who it is, and says it from then on ([`Permissions::set_own_card`]).
type Keeper =
    Arc<dyn Fn(&Permissions, &Principal, OwnChange) -> Result<(), Sentence> + Send + Sync>;

/// Hands one end of a stream to an app of this phone, for the service it offers under that name; `false` when it does not run
/// ([`Permissions::hand_apps_with`]).
#[cfg(unix)]
type Door = Arc<
    dyn Fn(&Principal, &athena_api::ServiceName, std::os::unix::net::UnixStream) -> bool
        + Send
        + Sync,
>;

struct Inner {
    state: Mutex<State>,
    path: Option<PathBuf>,
    changed: watch::Sender<u64>,
    cards: Cards,
    keeper: Mutex<Option<Keeper>>,
    #[cfg(unix)]
    door: Mutex<Option<Door>>,
}

/// A cheap handle; clones share one table.
#[derive(Clone)]
pub struct Permissions {
    inner: Arc<Inner>,
}

/// Seconds since the Unix epoch. A clock before 1970 reads as zero, which only ever makes a
/// grant last longer by the clock's own error, never allows an expired one after the fact.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Permissions {
    fn build(
        table: GrantTable,
        services: ServiceTable,
        app_links: AppLinkTable,
        path: Option<PathBuf>,
        cards: Cards,
    ) -> Self {
        let (changed, _) = watch::channel(0);
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    table,
                    services,
                    app_links,
                    audit: AuditLog::new(AUDIT_CAPACITY),
                    requests: VecDeque::new(),
                    denied_apps: VecDeque::new(),
                    pairings: Vec::new(),
                    generation: 0,
                }),
                path,
                changed,
                cards,
                keeper: Mutex::new(None),
                #[cfg(unix)]
                door: Mutex::new(None),
            }),
        }
    }

    /// A table that lives and dies with the process.
    pub fn in_memory() -> Self {
        Self::build(
            GrantTable::new(),
            ServiceTable::default(),
            AppLinkTable::default(),
            None,
            Cards::in_memory(),
        )
    }

    /// The table stored in `directory`: empty if nothing is stored, an error if what is stored is
    /// not a table (it is never replaced).
    pub fn open(directory: &Path) -> Result<Self, PermissionError> {
        let path = directory.join(FILE);
        let table = match std::fs::read(&path) {
            Ok(bytes) => GrantTable::from_json(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => GrantTable::new(),
            Err(e) => return Err(e.into()),
        };
        let services = services::read(&path)?;
        let app_links = app_links::read(&path)?;
        Ok(Self::build(
            table,
            services,
            app_links,
            Some(path),
            Cards::open(directory),
        ))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A panic while holding the lock cannot leave the table half changed (changes are made on
        // a copy and swapped in), so the data behind a poisoned lock is still whole.
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, table: &GrantTable) -> std::io::Result<()> {
        match &self.inner.path {
            Some(path) => store::write(path, &table.to_json()),
            None => Ok(()),
        }
    }

    /// The table as it is stored now, empty when no file is; `None` when it lives in memory only.
    fn stored(&self) -> Result<Option<GrantTable>, PermissionError> {
        let Some(path) = &self.inner.path else {
            return Ok(None);
        };
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(GrantTable::from_json(&bytes)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Some(GrantTable::new())),
            Err(e) => Err(e.into()),
        }
    }

    /// Apply `change` to a copy, save the copy, then make it the table and tell every watcher.
    fn change<T>(
        &self,
        change: impl FnOnce(&mut GrantTable) -> Result<T, TableError>,
    ) -> Result<T, PermissionError> {
        self.change_locked(&mut self.state(), change)
    }

    fn change_locked<T>(
        &self,
        state: &mut State,
        change: impl FnOnce(&mut GrantTable) -> Result<T, TableError>,
    ) -> Result<T, PermissionError> {
        // From what is stored, not from what this process last read: `athena grant` or `athena revoke` may have run since,
        // and saving over it would bring back what was taken away.
        let _lock = (self.inner.path.as_ref())
            .map(|path| store::lock(&path.with_extension("lock")))
            .transpose()?;
        if let Some(stored) = self.stored()?
            && stored != state.table
        {
            state.table = stored;
            self.bump(state);
        }
        let mut next = state.table.clone();
        let result = change(&mut next)?;
        if next != state.table {
            // First, so that a device that is let go never keeps what it was allowed beside its pairing.
            self.keep_services(state, &next)?;
            self.save(&next)?;
            state.table = next;
            self.bump(state);
        }
        Ok(result)
    }

    pub fn grant(
        &self,
        principal: Principal,
        capability: Capability,
        lifetime: Lifetime,
    ) -> Result<(), PermissionError> {
        let mut state = self.state();
        self.grant_locked(&mut state, principal.clone(), capability, lifetime)?;
        state.denied_apps.retain(|p| p != &principal);
        let before = state.requests.len();
        state.requests.retain(|r| r.principal != principal);
        if before != state.requests.len() {
            self.bump(&mut state);
        }
        Ok(())
    }
    fn grant_locked(
        &self,
        state: &mut State,
        principal: Principal,
        capability: Capability,
        lifetime: Lifetime,
    ) -> Result<(), PermissionError> {
        let granted_at = now();
        self.change_locked(state, |table| {
            table.prune(granted_at);
            table.grant(Grant {
                principal,
                capability,
                lifetime,
                granted_at,
            })
        })
    }

    /// Apply an explicit answer from the permission UI. A stale notification,
    /// second tap, or unrelated caller cannot create a grant or a refusal.
    pub fn answer_app(
        &self,
        principal: &Principal,
        grant: Option<Lifetime>,
    ) -> Result<bool, PermissionError> {
        let mut state = self.state();
        let Some(index) = state
            .requests
            .iter()
            .position(|r| r.principal == *principal && r.capability == Capability::LocalApi)
        else {
            return Ok(false);
        };
        if let Some(lifetime) = grant {
            self.grant_locked(
                &mut state,
                principal.clone(),
                Capability::LocalApi,
                lifetime,
            )?;
        } else {
            if state.denied_apps.len() == MAX_REQUESTS {
                state.denied_apps.pop_front();
            }
            state.denied_apps.push_back(principal.clone());
        }
        state.requests.remove(index);
        self.bump(&mut state);
        Ok(true)
    }

    pub fn revoke(
        &self,
        principal: &Principal,
        capability: Capability,
    ) -> Result<bool, PermissionError> {
        self.change(|table| Ok(table.revoke(principal, capability)))
    }

    pub fn revoke_principal(&self, principal: &Principal) -> Result<usize, PermissionError> {
        self.change(|table| Ok(table.revoke_principal(principal)))
    }

    /// Whether `principal` may use `capability` right now. Not recorded: for a session that is
    /// already running and asks again.
    pub fn check(&self, principal: &Principal, capability: Capability) -> Decision {
        self.state().table.check(principal, capability, now())
    }

    /// [`check`](Self::check) at the moment a caller asks to begin, and record the answer.
    pub fn admit(&self, principal: &Principal, capability: Capability) -> bool {
        let at = now();
        let mut state = self.state();
        let decision = state.table.check(principal, capability, at);
        state.audit.record(AuditEntry {
            at,
            principal: principal.clone(),
            capability,
            outcome: match decision {
                Decision::Allow => Outcome::Allowed,
                Decision::Deny(_)
                    if capability == Capability::LocalApi
                        && matches!(principal, Principal::App { .. }) =>
                {
                    Outcome::Waiting
                }
                Decision::Deny(why) => Outcome::Denied(why),
            },
        });
        if let Decision::Deny(_) = decision
            && state.note_request(principal, capability, at)
        {
            self.bump(&mut state);
        }
        decision.is_allowed()
    }

    /// Remember that `principal` asked for `capability` and was refused, for a person to answer. Used by the protocols
    /// that refuse a stranger before `admit` is reached.
    pub fn note_request(&self, principal: &Principal, capability: Capability) {
        let at = now();
        let mut state = self.state();
        state.audit.record(AuditEntry {
            at,
            principal: principal.clone(),
            capability,
            outcome: Outcome::Denied(athena_core::Deny::NoGrant),
        });
        if state.note_request(principal, capability, at) {
            self.bump(&mut state);
        }
    }

    /// Keep what a device said about itself when it knocked (shown with its request and in the list of who is allowed).
    /// Only a remote device has a card; an app is named by the system.
    pub fn note_card(&self, principal: &Principal, card: Card) {
        let Principal::Peer { key } = principal else {
            return;
        };
        if self.inner.cards.note(key, card, now()) {
            let mut state = self.state();
            self.bump(&mut state);
        }
    }

    /// What the device `principal` last said about itself, if it said anything.
    pub fn card(&self, principal: &Principal) -> Option<Card> {
        match principal {
            Principal::Peer { key } => self.inner.cards.card(key),
            Principal::App { .. } => None,
        }
    }

    /// What this device says about itself in every answer; `None` says nothing.
    pub fn set_own_card(&self, card: Option<Card>) {
        self.inner.cards.set_own(card);
    }

    pub fn own_card(&self) -> Option<Card> {
        self.inner.cards.own()
    }

    /// Let a device this one lets in change this device's name and picture: `keeper` keeps the change where this device
    /// keeps who it is and says it from then on. Without one such a request is answered "unavailable". It may block (it
    /// writes files): it is never run on the network's own threads.
    pub fn keep_changes_with(
        &self,
        keeper: impl Fn(&Permissions, &Principal, OwnChange) -> Result<(), Sentence>
        + Send
        + Sync
        + 'static,
    ) {
        *self.inner.keeper.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(keeper));
    }

    /// How an app that offers a service is given its streams. It may block: it is never run on the network's own threads.
    #[cfg(unix)]
    pub fn hand_apps_with(
        &self,
        door: impl Fn(&Principal, &athena_api::ServiceName, std::os::unix::net::UnixStream) -> bool
        + Send
        + Sync
        + 'static,
    ) {
        *self.inner.door.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(door));
    }

    #[cfg(unix)]
    pub(crate) fn hand_to_app(
        &self,
        app: &Principal,
        service: &athena_api::ServiceName,
        stream: std::os::unix::net::UnixStream,
    ) -> bool {
        let door = (self.inner.door.lock().unwrap_or_else(|e| e.into_inner())).clone();
        door.is_some_and(|door| door(app, service, stream))
    }

    /// Keep `change`, asked by `principal`; `None` when this device takes no changes.
    pub(crate) fn keep_change(
        &self,
        principal: &Principal,
        change: OwnChange,
    ) -> Option<Result<(), Sentence>> {
        let keeper = self
            .inner
            .keeper
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        Some(keeper(self, principal, change))
    }

    /// Who asked and was refused, newest last. Bounded; asking again does not add a second entry.
    pub fn requests(&self) -> Vec<Request> {
        self.state().requests.iter().cloned().collect()
    }

    /// Forget a request without allowing it.
    pub fn dismiss(&self, principal: &Principal) {
        let mut state = self.state();
        let before = state.requests.len();
        state.requests.retain(|r| &r.principal != principal);
        if state.requests.len() != before {
            self.bump(&mut state);
        }
    }

    /// Tell every watcher (live sessions, an open screen) that something they show or depend on changed.
    fn bump(&self, state: &mut State) {
        state.generation += 1;
        self.inner.changed.send_replace(state.generation);
    }

    /// Record that a session was ended because its grant went away.
    pub fn record_cut(&self, principal: &Principal, capability: Capability) {
        let mut state = self.state();
        state.audit.record(AuditEntry {
            at: now(),
            principal: principal.clone(),
            capability,
            outcome: Outcome::Cut,
        });
        // An open screen lists it.
        self.bump(&mut state);
    }

    pub fn granted(&self, principal: &Principal) -> Vec<Capability> {
        self.state().table.granted(principal, now())
    }

    /// Read the grant and the outstanding request under the same lock, without recording a new request.
    pub fn standing(&self, principal: &Principal, capability: Capability) -> Standing {
        let state = self.state();
        match state.table.lifetime(principal, capability) {
            Some(lifetime) if lifetime.holds_at(now()) => Standing::Allowed(lifetime),
            _ if state.requests.iter().any(|request| {
                request.principal == *principal && request.capability == capability
            }) =>
            {
                Standing::Asking
            }
            _ if capability == Capability::LocalApi && state.denied_apps.contains(principal) => {
                Standing::Refused
            }
            _ => Standing::NotAllowed,
        }
    }

    /// Seconds until the grant ends, or `None` for both unlimited and absent grants. For authorization use `standing`.
    pub fn seconds_left(&self, principal: &Principal, capability: Capability) -> Option<u64> {
        self.state()
            .table
            .seconds_left(principal, capability, now())
    }

    /// Replace the table with what is stored now, for a process that was told another one changed
    /// the file. A stored table that is not valid changes nothing and is reported. Sessions that
    /// lose their grant by this are cut like by any other change.
    pub fn reload(&self) -> Result<(), PermissionError> {
        if self.inner.path.is_none() {
            return Ok(());
        }
        let mut state = self.state();
        let loaded = self.stored()?.unwrap_or_default();
        let services = self.stored_services()?.unwrap_or_default();
        let app_links = self.stored_app_links()?.unwrap_or_default();
        if loaded != state.table || services != state.services || app_links != state.app_links {
            state.table = loaded;
            state.services = services;
            state.app_links = app_links;
            self.bump(&mut state);
        }
        Ok(())
    }

    /// Tell every watcher that something they show changed outside the table (the host was switched on or off), so that an
    /// open screen reads it again.
    pub fn touch(&self) {
        let mut state = self.state();
        self.bump(&mut state);
    }

    /// Wakes whenever any grant is made, replaced or revoked.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.inner.changed.subscribe()
    }

    pub fn list(&self) -> Vec<Grant> {
        self.state().table.iter().cloned().collect()
    }

    pub fn audit(&self) -> Vec<AuditEntry> {
        self.state().audit.entries().cloned().collect()
    }

    /// Show a pairing with `principal`: the person taps `numbers` (in this screen's order) in a sequence of their own; the
    /// sequence arrives on the receiver (dropped, with no answer, when the pairing is replaced or ends). `None` when as many
    /// pairings are open as are shown at once. A device that asks again replaces its own pairing.
    pub fn pairing_shown(
        &self,
        principal: &Principal,
        numbers: Vec<u8>,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<Vec<u8>>>> {
        let mut state = self.state();
        state.pairings.retain(|p| &p.request.principal != principal);
        if state.pairings.len() >= MAX_PAIRINGS {
            return None;
        }
        let (answer, answered) = tokio::sync::oneshot::channel();
        state.pairings.push(Pairing {
            request: PairingRequest {
                principal: principal.clone(),
                numbers,
                at: now(),
            },
            answer: Some(answer),
        });
        self.bump(&mut state);
        Some(answered)
    }

    /// The pairings shown now, oldest first.
    pub fn pairings(&self) -> Vec<PairingRequest> {
        self.state()
            .pairings
            .iter()
            .map(|p| p.request.clone())
            .collect()
    }

    /// The person tapped `sequence` for the pairing with `principal` (none: they cancelled). `false` when no such pairing is
    /// open (or it was answered already).
    pub fn answer_pairing(&self, principal: &Principal, sequence: Option<Vec<u8>>) -> bool {
        let mut state = self.state();
        let Some(answer) = state
            .pairings
            .iter_mut()
            .find(|p| &p.request.principal == principal)
            .and_then(|p| p.answer.take())
        else {
            return false;
        };
        answer.send(sequence).is_ok()
    }

    /// The pairing with `principal` is over, whatever its end: it is no longer shown.
    pub fn pairing_ended(&self, principal: &Principal) {
        let mut state = self.state();
        let before = state.pairings.len();
        state.pairings.retain(|p| &p.request.principal != principal);
        if state.pairings.len() != before {
            self.bump(&mut state);
        }
    }

    /// Whether `principal` is paired with this device: it may use this phone's ADB, or run commands on this computer, until
    /// either side unpairs.
    pub fn paired(&self, principal: &Principal) -> bool {
        let state = self.state();
        [Capability::AdbTunnel, Capability::Shell]
            .into_iter()
            .any(|capability| state.table.lifetime(principal, capability) == Some(Lifetime::Always))
    }

    /// The person tapped the same sequence on both devices: `principal` is paired with this device, which lets it do what
    /// `allows` names (this phone's ADB, this computer's commands) until either side unpairs.
    pub fn pair(&self, principal: Principal, allows: Capability) -> Result<(), PermissionError> {
        self.grant(principal, allows, Lifetime::Always)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_core::PeerKey;

    fn peer(n: u8) -> Principal {
        Principal::peer(PeerKey::from_bytes([n; 32]))
    }

    #[test]
    fn standing_distinguishes_revocation_expiry_and_an_unlimited_grant() {
        let permissions = Permissions::in_memory();
        let caller = peer(1);
        let cap = Capability::AdbTunnel;
        assert!(!permissions.admit(&caller, cap));
        assert_eq!(permissions.standing(&caller, cap), Standing::Asking);
        assert_eq!(
            permissions.standing(&caller, Capability::Shell),
            Standing::NotAllowed
        );
        let timed = Lifetime::from_now(now(), 3600);
        permissions.grant(caller.clone(), cap, timed).unwrap();
        assert_eq!(permissions.standing(&caller, cap), Standing::Allowed(timed));
        assert!(!permissions.paired(&caller));
        permissions.revoke(&caller, cap).unwrap();
        assert_eq!(permissions.standing(&caller, cap), Standing::NotAllowed);
        permissions
            .grant(caller.clone(), cap, Lifetime::Until { unix: 1 })
            .unwrap();
        assert_eq!(permissions.standing(&caller, cap), Standing::NotAllowed);
        permissions
            .grant(caller.clone(), cap, Lifetime::Always)
            .unwrap();
        assert_eq!(
            permissions.standing(&caller, cap),
            Standing::Allowed(Lifetime::Always)
        );
        assert!(permissions.paired(&caller));
    }

    #[test]
    fn grants_survive_a_restart_and_revocations_too() {
        let dir = tempfile::tempdir().unwrap();
        let first = Permissions::open(dir.path()).unwrap();
        first
            .grant(peer(1), Capability::AdbTunnel, Lifetime::Always)
            .unwrap();
        first
            .grant(peer(2), Capability::AdbTunnel, Lifetime::Always)
            .unwrap();
        first.revoke(&peer(2), Capability::AdbTunnel).unwrap();
        let second = Permissions::open(dir.path()).unwrap();
        assert!(second.check(&peer(1), Capability::AdbTunnel).is_allowed());
        assert!(!second.check(&peer(2), Capability::AdbTunnel).is_allowed());
    }

    /// A service keeps running while `athena grant` and `athena revoke` run beside it.
    #[test]
    fn a_running_service_takes_what_another_process_grants_and_revokes() {
        let home = tempfile::tempdir().unwrap();
        let service = Permissions::open(home.path()).unwrap();
        let allowed = |n| service.check(&peer(n), Capability::Shell).is_allowed();
        let command = || Permissions::open(home.path()).unwrap();
        command()
            .grant(peer(1), Capability::Shell, Lifetime::Always)
            .unwrap();
        service.reload().unwrap();
        assert!(allowed(1));
        command().revoke_principal(&peer(1)).unwrap();
        service.reload().unwrap();
        assert!(!allowed(1));
        // Not told yet, a change made here must not bring back what was revoked there.
        service
            .grant(peer(2), Capability::Shell, Lifetime::Always)
            .unwrap();
        command().revoke_principal(&peer(2)).unwrap();
        service
            .grant(peer(3), Capability::Shell, Lifetime::Always)
            .unwrap();
        assert!(!allowed(2) && allowed(3));
        assert!(!command().check(&peer(2), Capability::Shell).is_allowed());
    }

    #[test]
    fn changes_made_at_once_by_two_processes_are_all_kept() {
        let home = tempfile::tempdir().unwrap();
        let open = || Permissions::open(home.path()).unwrap();
        let first = open();
        for n in 0..20 {
            first
                .grant(peer(n), Capability::Shell, Lifetime::Always)
                .unwrap();
        }
        // Each has its own table and mutex, as two processes do; both read all twenty.
        let second = open();
        std::thread::scope(|both| {
            both.spawn(|| {
                for n in 0..20 {
                    first.revoke_principal(&peer(n)).unwrap();
                }
            });
            both.spawn(|| {
                for n in 100..120 {
                    second
                        .grant(peer(n), Capability::Shell, Lifetime::Always)
                        .unwrap();
                }
            });
        });
        let kept = open();
        let allowed = |n| kept.check(&peer(n), Capability::Shell).is_allowed();
        assert!((0..20).all(|n| !allowed(n)), "a revocation was lost");
        assert!((100..120).all(allowed), "a grant was lost");
    }

    #[test]
    fn a_stored_file_that_is_not_a_table_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), b"not json").unwrap();
        assert!(Permissions::open(dir.path()).is_err());
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"not json");
    }

    #[test]
    fn a_failed_save_changes_nothing() {
        // A path whose parent is a file: creating the folder, and so saving, cannot succeed.
        let blocker = tempfile::NamedTempFile::new().unwrap();
        let broken = Permissions::build(
            GrantTable::new(),
            ServiceTable::default(),
            AppLinkTable::default(),
            Some(blocker.path().join(FILE)),
            Cards::in_memory(),
        );
        let watcher = broken.subscribe();
        assert!(
            broken
                .grant(peer(1), Capability::AdbTunnel, Lifetime::Always)
                .is_err()
        );
        assert!(!broken.check(&peer(1), Capability::AdbTunnel).is_allowed());
        assert!(broken.list().is_empty());
        assert!(
            !watcher.has_changed().unwrap(),
            "a failed change woke a session"
        );
    }

    #[test]
    fn watchers_are_woken_only_by_real_changes() {
        let permissions = Permissions::in_memory();
        let mut watcher = permissions.subscribe();
        assert!(!watcher.has_changed().unwrap());
        permissions
            .grant(peer(1), Capability::AdbTunnel, Lifetime::Always)
            .unwrap();
        assert!(watcher.has_changed().unwrap());
        watcher.borrow_and_update();
        // Revoking what is not there changes nothing and wakes nobody.
        assert!(!permissions.revoke(&peer(9), Capability::AdbTunnel).unwrap());
        assert!(!watcher.has_changed().unwrap());
        assert!(permissions.revoke(&peer(1), Capability::AdbTunnel).unwrap());
        assert!(watcher.has_changed().unwrap());
    }

    #[test]
    fn a_stranger_asking_wakes_an_open_screen_once_and_the_answer_clears_it() {
        let permissions = Permissions::in_memory();
        let mut screen = permissions.subscribe();
        assert!(!screen.has_changed().unwrap());

        // Refused at the tunnel, and again at the control protocol: one request, one wake-up.
        assert!(!permissions.admit(&peer(7), Capability::AdbTunnel));
        assert!(
            screen.has_changed().unwrap(),
            "an untouched screen was not told of the request"
        );
        assert_eq!(permissions.requests().len(), 1);
        screen.borrow_and_update();
        permissions.note_request(&peer(7), Capability::AdbTunnel);
        assert!(
            !screen.has_changed().unwrap(),
            "a repeated knock woke the screen again"
        );

        // Allowing answers the request at once, and the screen is told.
        permissions
            .grant(peer(7), Capability::AdbTunnel, Lifetime::Always)
            .unwrap();
        assert!(screen.has_changed().unwrap());
        assert!(permissions.requests().is_empty());

        // Dismissing wakes the screen; dismissing what is not there does not.
        screen.borrow_and_update();
        permissions.note_request(&peer(8), Capability::AdbTunnel);
        screen.borrow_and_update();
        permissions.dismiss(&peer(8));
        assert!(screen.has_changed().unwrap());
        screen.borrow_and_update();
        permissions.dismiss(&peer(8));
        assert!(!screen.has_changed().unwrap());
        assert!(permissions.requests().is_empty());
    }

    fn an_app() -> Principal {
        Principal::app(
            0,
            "dev.example.tool",
            athena_core::Cert::from_bytes([1; 32]),
        )
    }

    #[test]
    fn an_app_cannot_use_the_tunnel_and_a_device_cannot_use_the_local_api_even_when_asked_and_allowed()
     {
        let permissions = Permissions::in_memory();
        // Neither kind can be granted what is for the other, so nothing can be allowed by mistake.
        assert!(
            permissions
                .grant(an_app(), Capability::AdbTunnel, Lifetime::Always)
                .is_err()
        );
        assert!(
            permissions
                .grant(peer(1), Capability::LocalApi, Lifetime::Always)
                .is_err()
        );
        assert!(!permissions.admit(&an_app(), Capability::AdbTunnel));
        assert!(!permissions.admit(&peer(1), Capability::LocalApi));
        // Asking for what is not for you is not a question for a person: it never reaches the list.
        assert!(permissions.requests().is_empty());
        assert!(permissions.list().is_empty());
    }

    #[test]
    fn local_requests_wait_until_one_explicit_answer_and_retry_starts_clean() {
        let p = Permissions::in_memory();
        let app = an_app();
        let cap = Capability::LocalApi;
        assert_eq!(p.standing(&app, cap), Standing::NotAllowed);
        assert!(!p.answer_app(&app, None).unwrap());
        assert!(!p.answer_app(&app, Some(Lifetime::Always)).unwrap());
        for _ in 0..3 {
            assert!(!p.admit(&app, cap));
            assert_eq!(p.standing(&app, cap), Standing::Asking);
            assert!(!p.check(&app, cap).is_allowed());
        }
        assert_eq!(p.requests().len(), 1);
        assert!(p.audit().iter().all(|e| e.outcome == Outcome::Waiting));
        assert!(p.answer_app(&app, None).unwrap());
        assert_eq!(p.standing(&app, cap), Standing::Refused);
        assert!(!p.answer_app(&app, Some(Lifetime::Always)).unwrap());
        assert!(!p.admit(&app, cap));
        assert_eq!(p.standing(&app, cap), Standing::Asking);
        assert!(p.answer_app(&app, Some(Lifetime::Always)).unwrap());
        assert!(!p.answer_app(&app, None).unwrap());
        assert_eq!(p.standing(&app, cap), Standing::Allowed(Lifetime::Always));
        p.revoke_principal(&app).unwrap();
        assert_eq!(p.standing(&app, cap), Standing::NotAllowed);
        assert!(!p.admit(&app, cap));
        p.dismiss(&app);
        assert_eq!(p.standing(&app, cap), Standing::NotAllowed);
    }

    #[test]
    fn an_app_that_asks_for_the_local_api_is_asked_about_and_then_allowed_or_dismissed() {
        let permissions = Permissions::in_memory();
        assert!(!permissions.admit(&an_app(), Capability::LocalApi));
        let asked = permissions.requests();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].principal, an_app());
        assert_eq!(asked[0].capability, Capability::LocalApi);
        permissions
            .grant(an_app(), Capability::LocalApi, Lifetime::Always)
            .unwrap();
        assert!(permissions.requests().is_empty());
        assert!(permissions.admit(&an_app(), Capability::LocalApi));
        // Revoking the app takes its grant away at once and leaves a device's alone.
        permissions
            .grant(peer(1), Capability::AdbTunnel, Lifetime::Always)
            .unwrap();
        assert_eq!(permissions.revoke_principal(&an_app()).unwrap(), 1);
        assert!(
            !permissions
                .check(&an_app(), Capability::LocalApi)
                .is_allowed()
        );
        assert!(
            permissions
                .check(&peer(1), Capability::AdbTunnel)
                .is_allowed()
        );
    }

    #[test]
    fn what_a_remote_device_is_told_it_may_do_never_includes_what_an_app_holds() {
        let permissions = Permissions::in_memory();
        permissions
            .grant(an_app(), Capability::LocalApi, Lifetime::Always)
            .unwrap();
        permissions
            .grant(peer(1), Capability::AdbTunnel, Lifetime::Always)
            .unwrap();
        // `granted` is what the control protocol tells a connecting device.
        assert_eq!(permissions.granted(&peer(1)), vec![Capability::AdbTunnel]);
        assert!(permissions.granted(&peer(2)).is_empty());
        assert_eq!(permissions.granted(&an_app()), vec![Capability::LocalApi]);
    }

    #[test]
    fn apps_cannot_push_a_devices_question_out_of_the_list_nor_the_other_way_round() {
        let permissions = Permissions::in_memory();
        permissions.admit(&peer(1), Capability::AdbTunnel);
        for n in 0..(MAX_REQUESTS as u8 + 3) {
            let app = Principal::app(
                0,
                format!("dev.example.app{n}"),
                athena_core::Cert::from_bytes([n; 32]),
            );
            permissions.admit(&app, Capability::LocalApi);
        }
        let kept = permissions.requests();
        assert_eq!(
            kept.iter().filter(|r| r.principal == peer(1)).count(),
            1,
            "the device's question was pushed out"
        );
        assert_eq!(
            kept.iter()
                .filter(|r| r.principal.audience() == athena_api::Audience::App)
                .count(),
            MAX_REQUESTS
        );
    }

    #[test]
    fn the_list_of_requests_is_bounded() {
        let permissions = Permissions::in_memory();
        for n in 0..(MAX_REQUESTS as u8 + 5) {
            permissions.admit(&peer(n), Capability::AdbTunnel);
        }
        let kept = permissions.requests();
        assert_eq!(kept.len(), MAX_REQUESTS);
        assert_eq!(kept.last().unwrap().principal, peer(MAX_REQUESTS as u8 + 4));
    }

    #[test]
    fn admission_is_recorded_whatever_the_answer() {
        let permissions = Permissions::in_memory();
        permissions
            .grant(peer(1), Capability::AdbTunnel, Lifetime::Always)
            .unwrap();
        assert!(permissions.admit(&peer(1), Capability::AdbTunnel));
        assert!(!permissions.admit(&peer(2), Capability::AdbTunnel));
        let outcomes: Vec<_> = permissions.audit().into_iter().map(|e| e.outcome).collect();
        assert_eq!(outcomes.len(), 2);
        assert_eq!(outcomes[0], Outcome::Allowed);
        assert!(matches!(outcomes[1], Outcome::Denied(_)));
    }
}
