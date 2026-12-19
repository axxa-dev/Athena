//! Athena on Android: the entry the system calls and the adapter between the interface and the owner.
//!
//! Empty on every other target, so building the whole workspace on a desktop needs no Android toolchain.
#![cfg(target_os = "android")]

mod crash;
mod java;
mod phones;
mod start;

use athena_api::Capability;
use athena_app::{
    network::Choices,
    owner::{Owner, app_standing},
    profile::{self, Profile},
};
use athena_core::{Lifetime, Outcome, PeerKey, Principal};
use athena_net::permissions::{Standing, now};
use athena_ui::{
    Accent, ActivityRow, Allow, AppId, AppRequest, AppRow, Appearance, Backend, DeviceId,
    DeviceRequest, DeviceRow, Face, Flag, NetworkChoices, ServiceInfo, StartMethod, Tone,
};
use std::{
    path::Path,
    process::Command,
    sync::{Arc, Mutex, OnceLock},
};
use xen::AndroidApp;

/// The one owner of this process. A knock at the broker service can start the process with no window at all, and the window
/// can come later into the same process: both must judge by the same permissions, so whoever asks first opens it.
fn shared_owner(directory: &Path) -> Result<Arc<Owner>, String> {
    static OWNER: OnceLock<Arc<Owner>> = OnceLock::new();
    static OPENING: Mutex<()> = Mutex::new(());
    let _opening = OPENING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(owner) = OWNER.get() {
        return Ok(owner.clone());
    }
    let owner = Arc::new(Owner::open(directory)?);
    // A paired device may rename this phone: its own pages read the name and picture again by themselves.
    owner.accept_card_changes(|words| log::info!("{words}"));
    let _ = OWNER.set(owner.clone());
    Ok(owner)
}

/// Whether the app that knocked may call the privileged service; see [`Owner::admit_app`]. A phone where the owner cannot
/// be opened refuses everyone.
pub(crate) fn admit_app(directory: &Path, user: u32, package: &str, certificate: &str) -> bool {
    match shared_owner(directory) {
        Ok(owner) => owner.admit_app(user, package, certificate),
        Err(error) => {
            log::error!("owner: {error}");
            false
        }
    }
}

/// Internal manager replies: -2 is an explicit Deny, -1 no active grant, 0 an unanswered request,
/// otherwise the grant's absolute deadline in milliseconds (i64::MAX for an unlimited grant).
/// `ask` first records the app as one that asks, so that it is left for a person to answer. A phone where the owner cannot be
/// opened refuses everyone.
pub(crate) fn app_answer(
    directory: &Path,
    user: u32,
    package: &str,
    certificate: &str,
    ask: bool,
) -> i64 {
    let owner = match shared_owner(directory) {
        Ok(owner) => owner,
        Err(error) => {
            log::error!("owner: {error}");
            return -1;
        }
    };
    if ask {
        owner.admit_app(user, package, certificate);
    }
    match app_standing(owner.permissions(), user, package, certificate) {
        Standing::Allowed(Lifetime::Always) => i64::MAX,
        Standing::Allowed(Lifetime::Until { unix }) => unix
            .checked_mul(1000)
            .and_then(|ms| i64::try_from(ms).ok())
            .unwrap_or(-1),
        Standing::Asking => 0,
        Standing::NotAllowed => -1,
        Standing::Refused => -2,
    }
}

/// The privileged process told what a client did or met (`IAthenaManager.report`): kept among the events, and every open
/// screen reads again. A kind this version does not know is kept as an error, so that nothing reported is silently lost.
pub(crate) fn record_event(directory: &Path, who: &str, what: &str, detail: &str) {
    let Ok(owner) = shared_owner(directory) else {
        return;
    };
    let (kind, detail) = match athena_app::events::Kind::from_id(what) {
        // A broker report describes an operation, never a user's decision.
        Some(athena_app::events::Kind::Granted | athena_app::events::Kind::DeniedByUser) => return,
        Some(kind) => (kind, detail.to_owned()),
        None => (athena_app::events::Kind::Error, format!("{what}: {detail}")),
    };
    owner.events().record(now(), who, kind, &detail);
    owner.permissions().touch();
}

/// The answer a person gave in the request panel drawn over other apps (`PermissionPanel.java`): 0 refuses (the request is
/// dismissed, so the app is told no and may ask again later), 1 allows for an hour, 2 until revoked. Whether it was kept.
pub(crate) fn answer_app(
    directory: &Path,
    user: u32,
    package: &str,
    certificate: &str,
    how: i32,
) -> bool {
    let Ok(owner) = shared_owner(directory) else {
        return false;
    };
    let Ok(principal) = Principal::from_app_id(&format!("{user}:{package}:{certificate}")) else {
        return false;
    };
    let grant = match how {
        0 => None,
        1 => Some(lifetime(Allow::OneHour)),
        2 => Some(lifetime(Allow::Always)),
        _ => return false,
    };
    owner.answer_app(&principal, grant).unwrap_or(false)
}

/// The colours the window is drawn with now, for what is drawn outside it (the request panel): background, surface, raised,
/// border, text, muted, accent, text on the accent, attention, danger, as `0xRRGGBB`. `system_dark` is the system's mode.
pub(crate) fn colours(directory: &Path, system_dark: bool) -> [i32; 10] {
    let owner = shared_owner(directory).ok();
    let setting = |key: &str| owner.as_ref().and_then(|owner| owner.settings().get(key));
    let appearance = setting("appearance")
        .and_then(|id| Appearance::from_id(&id))
        .unwrap_or_default();
    let accent = setting("accent")
        .and_then(|id| Accent::from_id(&id))
        .unwrap_or_default();
    let (p, _) = appearance.resolve(system_dark, accent);
    let rgb = |(r, g, b): (u8, u8, u8)| (i32::from(r) << 16) | (i32::from(g) << 8) | i32::from(b);
    [
        rgb(p.background),
        rgb(p.surface),
        rgb(p.raised),
        rgb(p.border),
        rgb(p.text),
        rgb(p.muted),
        rgb(p.accent),
        rgb(p.accent_ink),
        rgb(p.attention),
        rgb(p.danger),
    ]
}

/// Block until the permissions have changed since the generation `seen`; the generation now. See [`Owner::wait_change`].
pub(crate) fn wait_change(directory: &Path, seen: u64) -> u64 {
    match shared_owner(directory) {
        Ok(owner) => owner.wait_change(seen),
        Err(_) => {
            // No owner, so nothing will change: wait long rather than make the caller spin.
            std::thread::sleep(std::time::Duration::from_secs(30));
            seen
        }
    }
}

/// Something outside the permissions changed (the privileged process came or went): every open screen reads again.
pub(crate) fn touch(directory: &Path) {
    if let Ok(owner) = shared_owner(directory) {
        owner.permissions().touch();
    }
}

/// See [`start::pair`].
pub(crate) fn adb_pair(directory: &Path, host: &str, port: i32, code: &str) -> Result<(), String> {
    let owner = shared_owner(directory)?;
    start::pair(&owner, directory, host, port, code)
}

/// See [`start::run`].
pub(crate) fn adb_run(
    directory: &Path,
    host: &str,
    port: i32,
    command: &str,
) -> Result<String, String> {
    start::run(directory, host, port, command)
}

/// See [`start::paired`].
pub(crate) fn adb_paired(directory: &Path) -> bool {
    shared_owner(directory).is_ok_and(|owner| start::paired(&owner))
}

/// See [`start::mark_paired`].
pub(crate) fn adb_mark_paired(directory: &Path) -> bool {
    shared_owner(directory).is_ok_and(|owner| start::mark_paired(&owner).is_ok())
}

/// Allow the app for `seconds`, as the Allow button does. Only a debuggable build ever calls it (see `DebugReceiver.java`), to
/// try a grant that runs out in a second instead of an hour; the grant is the same one the Access page makes.
pub(crate) fn test_grant(
    directory: &Path,
    user: u32,
    package: &str,
    certificate: &str,
    seconds: u64,
) -> bool {
    let Ok(owner) = shared_owner(directory) else {
        return false;
    };
    let Ok(principal) = Principal::from_app_id(&format!("{user}:{package}:{certificate}")) else {
        return false;
    };
    owner
        .permissions()
        .grant(
            principal,
            Capability::LocalApi,
            Lifetime::from_now(now(), seconds),
        )
        .is_ok()
}
/// What the interface sees of the owner.
struct Bridge {
    owner: Arc<Owner>,
    activity: Arc<java::Activity>,
    /// Successfully rendered icons only. Previously invisible packages can become visible later.
    icons: std::sync::Mutex<std::collections::HashMap<String, bytes::Bytes>>,
    /// The other phones this phone reaches; `None` when their list could not be opened.
    desk: Option<Arc<phones::PhoneDesk>>,
}

/// Only Android's ADB manager or the local TLS property may select the tunnel destination.
/// A pending listener must not erase a working target from host startup.
pub(crate) fn refresh_wireless_port(directory: &Path, reported_port: i32) -> bool {
    let Ok(owner) = shared_owner(directory) else {
        return false;
    };
    if !owner.is_running() {
        return false;
    }
    let Some(port) = u16::try_from(reported_port)
        .ok()
        .filter(|port| *port != 0)
        .or_else(|| port_property(TLS_PORT))
    else {
        return false;
    };
    owner.set_adb_port(Some(port));
    true
}

const TLS_PORT: &str = "service.adb.tls.port";

fn port_property(name: &str) -> Option<u16> {
    let output = Command::new("getprop").arg(name).output().ok()?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
}

/// The port this device's ADB daemon listens on for wireless debugging, from the system's properties, or `None` when
/// wireless debugging is off or the property cannot be read by an application.
fn adb_port() -> Option<u16> {
    [TLS_PORT, "service.adb.tcp.port", "persist.adb.tcp.port"]
        .into_iter()
        .find_map(port_property)
}

/// A choice of the person's, or what it is until they choose.
fn flag_value(owner: &Owner, flag: Flag) -> bool {
    owner.settings().flag(flag.id(), flag.default())
}

/// Switch the host on: the ADB port is looked for again and the endpoint opened. Whether a port was found.
fn start_host(owner: &Owner) -> Result<bool, String> {
    let port = adb_port();
    owner.set_adb_port(port);
    start::speak_for_callers(owner);
    refresh_card(owner);
    // On the network as the person chose (athena_app::network); pairing itself needs the two devices beside each other
    // whatever that is (athena_net::pair).
    owner.start()?;
    Ok(port.is_some())
}

/// This phone's profile: the name and picture its person chose, or the name it is sold under.
fn own_profile(owner: &Owner) -> Profile {
    Profile::load_or(owner.home(), phone_name)
}

/// Say the profile as it is now in every answer to a computer, and on the network when its name changed while the host runs.
fn refresh_card(owner: &Owner) {
    let card = own_profile(owner).card();
    let before = owner.permissions().own_card().map(|card| card.name);
    let renamed = before != card.as_ref().map(|card| card.name.clone());
    owner.permissions().set_own_card(card);
    if renamed {
        owner.announce_again();
    }
}

/// The picture the person chose for this phone, made square by the system (`MainActivity.profilePicture`).
pub(crate) fn profile_picture(directory: &Path, rgba: &[u8]) -> Result<(), String> {
    let owner = shared_owner(directory)?;
    Profile::set_picture(owner.home(), rgba)?;
    refresh_card(&owner);
    owner.permissions().touch();
    Ok(())
}

/// What this phone is called in its answers to a computer: the name it is sold under, else its model.
fn phone_name() -> String {
    static MODEL: OnceLock<String> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            ["ro.product.marketname", "ro.product.model"]
                .iter()
                .find_map(|name| {
                    let output = Command::new("getprop").arg(name).output().ok()?;
                    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                    (!text.is_empty()).then_some(text)
                })
                .unwrap_or_else(|| "Android phone".to_owned())
        })
        .clone()
}

/// What a computer is called on this phone: the name it gave when it knocked, else one made from its key.
fn name_of(permissions: &athena_net::Permissions, principal: &Principal) -> String {
    permissions
        .card(principal)
        .map(|card| card.name)
        .unwrap_or_else(|| who(principal))
}

/// The picture a computer sent when it knocked.
fn face_of(permissions: &athena_net::Permissions, principal: &Principal) -> Option<Face> {
    let pixels = permissions.card(principal)?.pixels()?;
    Face::new(athena_api::card::PICTURE_SIDE, pixels)
}

/// The person pressed Turn off in the notification: the host stops and stays off until turned on again (the emergency
/// switch), and an open window is told.
pub(crate) fn stop_host(directory: &Path) {
    if let Ok(owner) = shared_owner(directory) {
        if let Err(error) = owner.set_turned_off(true) {
            log::error!("host: {error}");
        }
        owner.stop();
        owner.permissions().touch();
    }
}

/// The system refused the service that would hold a host started with no window: the host stops, since nothing holds the
/// process it runs in. Its person did not turn it off, so that is not kept: it comes back with the window or the next start.
pub(crate) fn release_host(directory: &Path) {
    if let Ok(owner) = shared_owner(directory) {
        owner.stop();
        owner.permissions().touch();
    }
}

/// Start on boot only when requested. The Android service owns its live ADB notification.
pub(crate) fn boot(directory: &Path) -> bool {
    shared_owner(directory).is_ok_and(|owner| flag_value(&owner, Flag::StartOnBoot))
        && resume_host(directory)
}

/// The host is on whenever Athena runs: the service that holds it was brought back by the system, or the app was updated,
/// with no window. Switched on again unless the person turned it off or chose not to keep it running.
pub(crate) fn resume_host(directory: &Path) -> bool {
    let Ok(owner) = shared_owner(directory) else {
        return false;
    };
    if owner.turned_off() || !flag_value(&owner, Flag::KeepAlive) {
        return false;
    }
    if let Err(error) = start_host(&owner) {
        log::error!("host: {error}");
        return false;
    }
    owner.permissions().touch();
    true
}

/// The system says the phone sleeps (its screen went off) or woke: the paired devices that follow it are told.
///
/// Whether discovery on this network may rest until it wakes: a sleeping phone that is reached beyond its network needs
/// neither to be found here nor to hear who else is, and every multicast packet on the network wakes it otherwise. A
/// phone reached on this network only is found by nothing else, so there it goes on.
pub(crate) fn asleep_changed(directory: &Path, asleep: bool) -> bool {
    let Ok(owner) = shared_owner(directory) else {
        return false;
    };
    owner.set_asleep(asleep);
    asleep
        && athena_app::network::Choices::read(owner.settings())
            .is_ok_and(|choices| choices.mode != athena_app::network::Mode::Lan)
}

/// Whether the person chose to have the privileged service started again when the phone has started.
pub(crate) fn service_on_boot(directory: &Path) -> bool {
    shared_owner(directory)
        .map(|owner| flag_value(&owner, Flag::ServiceOnBoot))
        .unwrap_or(false)
}

fn left(seconds: Option<u64>) -> String {
    match seconds {
        None => "Until revoked".to_owned(),
        Some(s) if s >= 3600 => format!("{} h left", s / 3600),
        Some(s) if s >= 60 => format!("{} min left", s / 60),
        Some(s) => format!("{s} s left"),
    }
}

fn ago(at: u64) -> String {
    let seconds = now().saturating_sub(at);
    match seconds {
        0..=4 => "just now".to_owned(),
        5..=59 => format!("{seconds} s ago"),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

fn lifetime(how: Allow) -> Lifetime {
    match how {
        Allow::OneHour => Lifetime::from_now(now(), 3600),
        Allow::Always => Lifetime::Always,
    }
}

/// Where an app is installed, when that is not the owner's own space.
fn place(user: u32) -> String {
    match user {
        0 => String::new(),
        n => format!("User {n}"),
    }
}

fn who(principal: &Principal) -> String {
    match principal {
        Principal::Peer { key } => {
            let text = key.to_string();
            format!("Computer {} {}", &text[..4], &text[4..8])
        }
        Principal::App { user, package, .. } => {
            if *user == 0 {
                format!("App {package}")
            } else {
                format!("App {package} (user {user})")
            }
        }
    }
}

impl Bridge {
    /// Switch the host on, have the other phones reached from its endpoint, and, when the person chose to keep it running,
    /// start the service that holds it with the window closed. Whether an ADB port was found.
    fn host_up(&self) -> Result<bool, String> {
        let found = start_host(&self.owner)?;
        if let Some(desk) = &self.desk {
            desk.endpoint_changed();
        }
        if flag_value(&self.owner, Flag::KeepAlive) {
            self.activity.host_service(true)?;
        }
        Ok(found)
    }

    /// The name an app shows, when the system tells it for an app of this phone's owner; its package name otherwise.
    fn app_label(&self, user: u32, package: &str) -> String {
        if user == 0
            && let Some(label) = self.activity.app_label(package)
        {
            return label;
        }
        package.to_owned()
    }

    /// One thing an app did, as the Activity page lists it.
    fn event_row(&self, event: &athena_app::events::Event, waiting: bool) -> ActivityRow {
        use athena_app::events::Kind;
        let api = |detail: &str| match detail {
            "shizuku" => "Shizuku".to_owned(),
            "stellar" => "Stellar".to_owned(),
            "athena" => "Athena".to_owned(),
            other => other.to_owned(),
        };
        let (tone, what, detail) = match event.kind {
            Kind::Attach => (
                Tone::Good,
                format!("Attached via {}", api(&event.detail)),
                String::new(),
            ),
            Kind::Ask => {
                let state = if waiting {
                    "Waiting for approval"
                } else {
                    "Requested access"
                };
                let label = if event.detail.is_empty() {
                    state.to_owned()
                } else {
                    format!("{state} via {}", api(&event.detail))
                };
                (Tone::Warn, label, String::new())
            }
            Kind::Granted => (Tone::Good, "Access granted".into(), String::new()),
            Kind::DeniedByUser => (Tone::Bad, "Access refused by you".into(), String::new()),
            Kind::Run => (Tone::Good, "Ran a command".to_owned(), event.detail.clone()),
            Kind::Call => (
                Tone::Good,
                "Called a system service".to_owned(),
                event.detail.clone(),
            ),
            Kind::Service => (
                Tone::Good,
                "Started its own service".to_owned(),
                event.detail.clone(),
            ),
            Kind::Permission => (
                Tone::Warn,
                "Changed an app's permission".to_owned(),
                event.detail.clone(),
            ),
            Kind::Blocked => (
                Tone::Warn,
                "Call blocked: no active permission".into(),
                event.detail.clone(),
            ),
            Kind::Unsupported => (
                Tone::Warn,
                "Asked for what Athena does not offer".to_owned(),
                event.detail.clone(),
            ),
            Kind::Error => (Tone::Bad, "Failed".to_owned(), event.detail.clone()),
        };
        let who = match Principal::from_app_id(&event.who) {
            Ok(Principal::App { user, package, .. }) => self.app_label(user, &package),
            _ => event.who.clone(),
        };
        ActivityRow {
            tone,
            what,
            who,
            detail,
            when: ago(event.at),
            count: event.count,
        }
    }

    fn app_apis(
        &self,
        live: Option<&ServiceInfo>,
        user: u32,
        package: &str,
        id: &str,
    ) -> Vec<String> {
        if let Some(service) = live {
            let routes = service.routes(user, package);
            if !routes.is_empty() {
                return routes;
            }
        }
        if let Some(api) = self.owner.events().last_api(id) {
            return vec![api.to_owned()];
        }
        if user == 0 {
            self.activity.app_apis(package)
        } else {
            Vec::new()
        }
    }
}

impl athena_ui::FontPicker for Bridge {
    fn pick(&self, reply: athena_ui::FontReply) -> Result<(), String> {
        self.activity.pick_font(reply)
    }

    fn saved(&self) -> Option<Vec<u8>> {
        athena_app::terminal_font::saved(self.owner.home())
    }

    fn save(&self, bytes: &[u8]) -> Result<(), String> {
        athena_app::terminal_font::save(self.owner.home(), bytes)
    }
}

impl Backend for Bridge {
    fn fonts(&self) -> Option<&dyn athena_ui::FontPicker> {
        Some(self)
    }
    fn identity(&self) -> String {
        self.owner.identity().to_string()
    }

    fn host_on(&self) -> bool {
        self.owner.is_running()
    }

    fn set_host(&self, on: bool) -> Result<(), String> {
        // Kept first: a host turned off in an emergency stays off, also when Athena starts again, until turned on here.
        self.owner.set_turned_off(!on)?;
        if !on {
            self.owner.stop();
            if let Some(desk) = &self.desk {
                desk.endpoint_changed();
            }
            return self.activity.host_service(false);
        }
        // A missing property is not evidence that wireless debugging is off.
        // Discovery and Binder update the listener after the host starts.
        self.host_up().map(|_| ())
    }

    fn connect_code(&self) -> Option<String> {
        self.owner.connect_code()
    }

    fn endpoints(&self) -> Vec<String> {
        self.owner
            .endpoints()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn network(&self) -> Option<NetworkChoices> {
        // Choices that cannot be read are shown as none made; turning the host on says what is wrong with them.
        let choices = Choices::read(self.owner.settings()).unwrap_or_default();
        Some(NetworkChoices {
            reach: choices.mode.id().to_owned(),
            relay: choices.relay.unwrap_or_default(),
            listen: choices
                .listen
                .map(|address| address.to_string())
                .unwrap_or_default(),
            discoverable: choices.discoverable,
            addresses: athena_net::local_addresses()
                .iter()
                .map(ToString::to_string)
                .collect(),
        })
    }

    fn set_network(&self, choices: &NetworkChoices) -> Result<bool, String> {
        let choices = Choices::parse(
            &choices.reach,
            &choices.relay,
            &choices.listen,
            choices.discoverable,
        )?;
        // The other phones are reached from the host's endpoint: they let go of the old one, and take the new one.
        self.owner.set_network(&choices, || {
            if let Some(desk) = &self.desk {
                desk.endpoint_changed();
            }
        })
    }

    fn devices(&self) -> Vec<DeviceRow> {
        let permissions = self.owner.permissions();
        let now = now();
        permissions
            .list()
            .into_iter()
            // A grant whose time is over allows nothing: it is not listed as if it did. The computer asks again.
            .filter(|grant| grant.lifetime.holds_at(now))
            .filter_map(|grant| {
                let Principal::Peer { key } = &grant.principal else {
                    return None;
                };
                let seconds = permissions.seconds_left(&grant.principal, grant.capability);
                Some(DeviceRow {
                    id: DeviceId(key.to_string()),
                    who: name_of(permissions, &grant.principal),
                    face: face_of(permissions, &grant.principal),
                    left: left(seconds),
                    always: seconds.is_none(),
                    seconds_left: seconds,
                    since: grant.granted_at,
                })
            })
            .collect()
    }

    fn revoke_device(&self, device: &DeviceId) -> Result<(), String> {
        let key: PeerKey = device.0.parse()?;
        self.owner
            .permissions()
            .revoke_principal(&Principal::peer(key))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn device_requests(&self) -> Vec<DeviceRequest> {
        let permissions = self.owner.permissions();
        permissions
            .pairings()
            .into_iter()
            .filter_map(|pairing| match &pairing.principal {
                Principal::Peer { key } => {
                    let text = key.to_string();
                    let card = permissions.card(&pairing.principal);
                    Some(DeviceRequest {
                        key: text.clone(),
                        id: DeviceId(text),
                        numbers: pairing.numbers.clone(),
                        name: card.as_ref().map(|card| card.name.clone()),
                        face: face_of(permissions, &pairing.principal),
                    })
                }
                Principal::App { .. } => None,
            })
            .collect()
    }

    fn answer_pairing(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), String> {
        let key: PeerKey = device.0.parse()?;
        if self
            .owner
            .permissions()
            .answer_pairing(&Principal::peer(key), sequence)
        {
            Ok(())
        } else {
            Err("That pairing has ended: pair again from the other device.".into())
        }
    }

    fn apps(&self) -> Vec<AppRow> {
        let permissions = self.owner.permissions();
        let now = now();
        let mut live = None;
        permissions
            .list()
            .into_iter()
            // As for computers: an app whose hour is over is not shown as allowed; it asks again.
            .filter(|grant| grant.lifetime.holds_at(now))
            .filter_map(|grant| {
                let id = grant.principal.app_id()?;
                let Principal::App { user, package, .. } = &grant.principal else {
                    return None;
                };
                let seconds = permissions.seconds_left(&grant.principal, grant.capability);
                Some(AppRow {
                    apis: self.app_apis(
                        live.get_or_insert_with(|| self.service()).as_ref(),
                        *user,
                        package,
                        &id,
                    ),
                    id: AppId(id),
                    label: self.app_label(*user, package),
                    package: package.clone(),
                    place: place(*user),
                    left: left(seconds),
                    always: seconds.is_none(),
                    seconds_left: seconds,
                    since: grant.granted_at,
                })
            })
            .collect()
    }

    fn revoke_app(&self, app: &AppId) -> Result<(), String> {
        let principal = Principal::from_app_id(&app.0)?;
        self.owner
            .permissions()
            .revoke_principal(&principal)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn app_requests(&self) -> Vec<AppRequest> {
        let mut live = None;
        self.owner
            .permissions()
            .requests()
            .into_iter()
            .filter_map(|request| {
                let id = request.principal.app_id()?;
                let Principal::App {
                    user,
                    package,
                    cert,
                } = &request.principal
                else {
                    return None;
                };
                Some(AppRequest {
                    apis: self.app_apis(
                        live.get_or_insert_with(|| self.service()).as_ref(),
                        *user,
                        package,
                        &id,
                    ),
                    id: AppId(id),
                    label: self.app_label(*user, package),
                    package: package.clone(),
                    place: place(*user),
                    signed_by: cert.to_string()[..16].to_owned(),
                })
            })
            .collect()
    }

    fn allow_app(&self, app: &AppId, how: Allow) -> Result<(), String> {
        let principal = Principal::from_app_id(&app.0)?;
        if self.owner.answer_app(&principal, Some(lifetime(how)))? {
            Ok(())
        } else {
            Err("This request has already ended.".into())
        }
    }

    fn dismiss_app(&self, app: &AppId) {
        if let Ok(principal) = Principal::from_app_id(&app.0) {
            let _ = self.owner.answer_app(&principal, None);
        }
    }

    fn activity(&self) -> Vec<ActivityRow> {
        let permissions = self.owner.permissions();
        let audit = permissions.audit();
        // A device retrying in a loop is one line, not a screenful.
        let mut network: Vec<(u64, ActivityRow)> = Vec::with_capacity(audit.len());
        let mut previous = None;
        for entry in audit {
            // Local calls have their own request/decision timeline. An audit
            // check alone neither establishes a connection nor refuses a user.
            if !matches!(&entry.principal, Principal::Peer { .. }) {
                continue;
            }
            let (tone, what) = match entry.outcome {
                Outcome::Allowed => (Tone::Good, "Connected"),
                Outcome::Denied(_) => (Tone::Warn, "Connection blocked: no active grant"),
                Outcome::Waiting => continue,
                Outcome::Cut => (Tone::Bad, "Cut off"),
            };
            let row = ActivityRow {
                tone,
                what: what.to_owned(),
                who: name_of(permissions, &entry.principal),
                detail: String::new(),
                when: ago(entry.at),
                count: 1,
            };
            let identity = (entry.principal, entry.capability, entry.outcome);
            match network.last_mut() {
                Some((at, last))
                    if previous.as_ref() == Some(&identity)
                        && entry.at.saturating_sub(*at) <= 120 =>
                {
                    last.count += 1;
                    last.when = row.when;
                    *at = entry.at;
                }
                _ => network.push((entry.at, row)),
            }
            previous = Some(identity);
        }
        let mut rows: Vec<_> = self
            .owner
            .app_activity()
            .into_iter()
            .map(|(event, waiting)| (event.at, self.event_row(&event, waiting)))
            .collect();
        rows.extend(network);
        // Newest first, the computers' and the apps' together.
        rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        rows.into_iter().map(|(_, row)| row).collect()
    }

    fn problems(&self) -> Vec<ActivityRow> {
        self.owner
            .events()
            .list()
            .iter()
            .filter(|event| event.kind.is_problem())
            .map(|event| self.event_row(event, false))
            .collect()
    }

    fn clear_activity(&self) {
        self.owner.events().clear();
        self.owner.permissions().touch();
    }

    fn copy(&self, text: &str) -> Result<(), String> {
        self.activity.copy(text)
    }

    fn reduced_motion(&self) -> bool {
        self.activity.reduced_motion()
    }

    fn system_dark(&self) -> Option<bool> {
        self.activity.night()
    }
    fn appearance(&self) -> Appearance {
        self.owner
            .settings()
            .get("appearance")
            .and_then(|id| Appearance::from_id(&id))
            .unwrap_or_default()
    }

    fn set_appearance(&self, appearance: Appearance) -> Result<(), String> {
        self.owner.settings().set("appearance", appearance.id())
    }

    fn accent(&self) -> Accent {
        self.owner
            .settings()
            .get("accent")
            .and_then(|id| Accent::from_id(&id))
            .unwrap_or_default()
    }

    fn set_accent(&self, accent: Accent) -> Result<(), String> {
        self.owner.settings().set("accent", &accent.id())
    }

    fn flag(&self, flag: Flag) -> bool {
        flag_value(&self.owner, flag)
    }

    fn set_flag(&self, flag: Flag, on: bool) -> Result<(), String> {
        // Keeping the host alive is the service that holds the process: while the host runs it follows the choice, and the
        // choice is only kept once the service has been asked, so that a refusal leaves both as they were.
        let service = flag == Flag::KeepAlive && self.owner.is_running();
        if service {
            self.activity.host_service(on)?;
        }
        if let Err(error) = self.owner.settings().set_flag(flag.id(), on) {
            if service {
                let _ = self.activity.host_service(!on);
            }
            return Err(error);
        }
        Ok(())
    }

    fn preference(&self, name: &str) -> Option<String> {
        self.owner.settings().get(&format!("ui.{name}"))
    }

    fn set_preference(&self, name: &str, value: &str) -> Result<(), String> {
        self.owner.settings().set(&format!("ui.{name}"), value)
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        self.activity.open_url(url)
    }

    fn profile_name(&self) -> Option<String> {
        Some(own_profile(&self.owner).name)
    }

    fn profile_face(&self) -> Option<Face> {
        Face::new(profile::SIDE, own_profile(&self.owner).picture?)
    }

    fn set_profile_name(&self, name: &str) -> Result<(), String> {
        Profile::set_name(self.owner.home(), name)?;
        refresh_card(&self.owner);
        Ok(())
    }

    fn choose_profile_picture(&self) -> Result<(), String> {
        self.activity.pick_picture()
    }

    fn clear_profile_picture(&self) -> Result<(), String> {
        Profile::clear_picture(self.owner.home())?;
        refresh_card(&self.owner);
        Ok(())
    }

    fn reset_identity(&self) -> Result<(), String> {
        if self.owner.reset_identity()? {
            // The host was on: it comes back with the new key, and its notification with the new line.
            self.set_host(true)?;
        }
        if let Some(desk) = &self.desk {
            desk.identity_replaced();
        }
        self.owner.permissions().touch();
        Ok(())
    }

    fn app_icon(&self, package: &str) -> Option<bytes::Bytes> {
        let mut icons = self.icons.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(icon) = icons.get(package) {
            return Some(icon.clone());
        }
        let icon = bytes::Bytes::from(self.activity.app_icon(package)?);
        icons.insert(package.to_owned(), icon.clone());
        Some(icon)
    }

    fn service(&self) -> Option<ServiceInfo> {
        let state = self.activity.service_state()?;
        let clients = self.activity.service_clients().unwrap_or_default();
        Some(ServiceInfo::parse(&state, &clients))
    }

    fn stop_service(&self) -> Result<(), String> {
        self.activity.stop_service()
    }

    fn start_service(&self, method: StartMethod) -> Result<(), String> {
        let name = match method {
            StartMethod::Wireless => "wireless",
            StartMethod::Root => "root",
            StartMethod::Restart => "restart",
        };
        if self.activity.start_service(name)? {
            Ok(())
        } else {
            Err("A start is already running.".to_owned())
        }
    }

    fn service_starting(&self) -> bool {
        self.activity.service_starting()
    }

    fn start_progress(&self) -> Option<String> {
        self.activity.start_progress()
    }

    fn adb_paired(&self) -> bool {
        start::paired(&self.owner)
    }

    fn root_available(&self) -> bool {
        self.activity.root_available()
    }

    fn begin_pairing(&self) -> Result<(), String> {
        self.activity.begin_pairing()
    }

    fn terminal_picker(&self, voice: bool) -> Option<String> {
        self.activity.terminal_picker(voice)
    }
    fn terminal_result(&self) -> Option<String> {
        self.activity.terminal_result()
    }

    fn wireless_restore(&self) -> Option<bool> {
        self.activity.wireless_restore()
    }

    fn configure_wireless_restore(&self) -> Result<(), String> {
        self.activity.configure_wireless_restore()
    }

    fn overlay_allowed(&self) -> Option<bool> {
        Some(self.activity.overlay_allowed())
    }

    fn open_overlay_settings(&self) -> Result<(), String> {
        self.activity.open_overlay_settings()
    }

    fn battery_use(&self) -> Option<athena_ui::BatteryUse> {
        // The numbers are `HostService`'s.
        match self.activity.battery_use()? {
            0 => Some(athena_ui::BatteryUse::Unrestricted),
            1 => Some(athena_ui::BatteryUse::Optimised),
            2 => Some(athena_ui::BatteryUse::Restricted),
            _ => None,
        }
    }

    fn open_battery_settings(&self) -> Result<(), String> {
        self.activity.open_battery_settings()
    }

    fn held_still(&self) -> Option<std::time::Duration> {
        self.owner.held_still().map(|held| held.longest)
    }

    fn open_battery_manager(&self) -> Result<(), String> {
        self.activity.open_battery_manager()
    }

    fn rivals(&self) -> Vec<athena_ui::Rival> {
        self.activity
            .service_rivals()
            .map(|lines| athena_ui::Rival::parse(&lines))
            .unwrap_or_default()
    }

    fn installed_managers(&self) -> Vec<String> {
        self.activity.installed_managers()
    }

    fn stop_rivals(&self) -> Result<u32, String> {
        self.activity
            .stop_rivals()
            .map(|count| u32::try_from(count).unwrap_or(0))
    }

    fn open_manager(&self, package: &str) -> Result<(), String> {
        self.activity.open_manager(package)
    }

    fn service_command(&self) -> String {
        // The class path is this app's own package file, which the phone itself says; `setsid` and `nohup` leave the process
        // running after the shell that started it ends, and the old one, if any, is ended first.
        "adb shell 'kill $(pidof athena_server) 2>/dev/null; CLASSPATH=$(pm path ro.athena | cut -d: -f2) setsid nohup app_process /system/bin --nice-name=athena_server ro.athena.server.Server >/dev/null 2>&1 </dev/null &'".to_owned()
    }

    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.owner.permissions().subscribe()
    }

    fn desk(&self) -> Option<Arc<dyn athena_ui::desktop::DesktopBackend>> {
        self.desk
            .clone()
            .map(|desk| desk as Arc<dyn athena_ui::desktop::DesktopBackend>)
    }
}

/// What reaches the system's log: Athena's own words from information up, and the libraries under it only from a warning up.
/// The network library says every packet it sends at information level, with the address it goes to: thousands of lines an
/// hour that any program allowed to read the log could read, each one written on the path every packet takes.
const LOG_FILTER: &str = "warn,athena=info";

/// What the system calls when the activity starts. The only entry.
// The one `unsafe` in this file. The system finds this function by its exact name in the shared library, so the name
// must not be mangled; Rust makes that attribute `unsafe` because a duplicate of the same name in another library
// would be resolved by the linker without any check. SAFETY: this library exports no other symbol of this name, and
// the host loads only this library for the activity.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_filter(
                android_logger::FilterBuilder::new()
                    .parse(LOG_FILTER)
                    .build(),
            )
            .with_tag("athena"),
    );
    let Some(directory) = app.internal_data_path() else {
        log::error!("no private data folder");
        return;
    };
    // The system's log is not readable on every phone, so every panic is also kept in the private folder (see crash.rs).
    crash::install(&directory);
    let owner = match shared_owner(&directory) {
        Ok(owner) => owner,
        Err(error) => {
            log::error!("owner: {error}");
            return;
        }
    };
    // SAFETY: both pointers are the ones this very `AndroidApp` was started with, and live as long as the process.
    let activity = match unsafe { java::Activity::from_raw(app.vm_as_ptr(), app.activity_as_ptr()) }
    {
        Ok(activity) => activity,
        Err(error) => {
            log::error!("activity: {error}");
            return;
        }
    };
    let activity = Arc::new(activity);
    let desk = match phones::PhoneDesk::open(owner.clone(), activity.clone()) {
        Ok(desk) => Some(Arc::new(desk)),
        Err(error) => {
            log::error!("desk: {error}");
            None
        }
    };
    let bridge = Arc::new(Bridge {
        owner,
        activity,
        icons: Default::default(),
        desk,
    });
    // The host is on whenever Athena runs, unless its person turned it off (the emergency switch under Background).
    if !bridge.owner.turned_off()
        && let Err(error) = bridge.host_up()
    {
        log::error!("host: {error}");
    }
    if let Err(error) = athena_ui::native::android(bridge, app) {
        log::error!("window: {error}");
    }
}
