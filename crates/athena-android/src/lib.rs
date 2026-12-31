//! Athena on Android: the entry the system calls and the adapter between the interface and the owner.
//!
//! Empty on every other target, so building the whole workspace on a desktop needs no Android toolchain.
#![cfg(target_os = "android")]

mod announce;
mod connections;
mod crash;
mod extensions;
mod java;
mod phones;
mod start;
mod updates;

use athena_api::{Capability, Said, Sentence, Words, languages::Language, sentence};
use athena_app::{
    languages::Languages,
    owner::{Owner, app_standing},
    profile::{self, Profile},
};
use athena_core::{Lifetime, Outcome, PeerKey, Principal};
use athena_net::permissions::{Standing, now};
use athena_ui::{
    Accent, ActivityRow, Allow, AppId, AppLinkRow, AppRequest, AppRow, Appearance, Backend,
    DeviceId, DeviceRequest, DeviceRow, Face, FailureStep, Failures, Flag, LanguageChoices,
    LanguageStep, NetworkChoices, ServiceInfo, StartMethod, Tone, UpdateStep, Updates,
};
use athena_view as view;
use std::{
    path::Path,
    process::Command,
    sync::{Arc, Mutex, OnceLock},
};
use xen::AndroidApp;

/// The one owner of this process. A knock at the broker service can start the process with no window at all, and the window
/// can come later into the same process: both must judge by the same permissions, so whoever asks first opens it.
fn shared_owner(directory: &Path) -> Result<Arc<Owner>, Sentence> {
    static OWNER: OnceLock<Arc<Owner>> = OnceLock::new();
    static OPENING: Mutex<()> = Mutex::new(());
    let _opening = OPENING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(owner) = OWNER.get() {
        return Ok(owner.clone());
    }
    let owner = Arc::new(Owner::open(directory)?);
    // A paired device may rename this phone: its own pages read the name and picture again by themselves.
    owner.accept_card_changes(|words| log::info!("{words}"));
    owner.set_adb_finder(start::only_local_port);
    let _ = OWNER.set(owner.clone());
    Ok(owner)
}

/// The languages of this process, kept beside the owner's settings. What is missing is fetched from here on.
fn shared_languages(directory: &Path) -> Result<Arc<Languages>, Sentence> {
    static LANGUAGES: OnceLock<Arc<Languages>> = OnceLock::new();
    let owner = shared_owner(directory)?;
    let open = || {
        let (home, settings) = (owner.home().to_owned(), owner.shared_settings());
        let changed = move || owner.permissions().touch();
        let languages = Arc::new(Languages::open(&home, settings, None, changed));
        match athena_net::web::Https::new() {
            Ok(web) => {
                phones::runtime().spawn(languages.clone().follow(web));
            }
            Err(error) => log::error!("web: {error}"),
        }
        languages
    };
    Ok(LANGUAGES.get_or_init(open).clone())
}

/// What everything is written in, for the texts Java shows. `device` is the language of the phone, where it was asked.
pub(crate) fn words(directory: &Path, device: Option<&str>) -> Words {
    let Ok(languages) = shared_languages(directory) else {
        return Words::ENGLISH;
    };
    if let Some(device) = device {
        languages.set_device(Language::from_locale(device));
    }
    languages.words()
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
pub(crate) fn adb_pair(
    directory: &Path,
    host: &str,
    port: i32,
    code: &str,
) -> Result<(), Sentence> {
    let owner = shared_owner(directory)?;
    start::pair(&owner, directory, host, port, code)
}

/// See [`start::run`].
pub(crate) fn adb_run(
    directory: &Path,
    host: &str,
    port: i32,
    command: &str,
) -> Result<String, Sentence> {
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
    languages: Arc<Languages>,
    updates: Arc<athena_app::updates::Updates>,
    extensions: extensions::Shelf,
    /// What was kept of the times Athena failed here.
    kept: incidents::Folder,
}

/// The tunnel's destination is what Android's ADB manager or the TLS property says; where an application may see neither,
/// the tunnel looks for it when a caller arrives (`start::only_local_port`).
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
fn start_host(owner: &Owner) -> Result<bool, Sentence> {
    let port = adb_port();
    owner.set_adb_port(port);
    start::speak_for_callers(owner);
    refresh_card(owner);
    // On the network as the person chose (athena_app::network); pairing itself needs the two devices beside each other
    // whatever that is (athena_net::pair).
    owner.start()?;
    connections::endpoint_changed();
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
pub(crate) fn profile_picture(directory: &Path, rgba: &[u8]) -> Result<(), Sentence> {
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
    let rests = asleep
        && athena_app::network::Choices::read(owner.settings())
            .is_ok_and(|choices| choices.mode != athena_app::network::Mode::Lan);
    owner.rest(rests);
    rests
}

/// Whether the person chose to have the privileged service started again when the phone has started.
pub(crate) fn service_on_boot(directory: &Path) -> bool {
    shared_owner(directory)
        .map(|owner| flag_value(&owner, Flag::ServiceOnBoot))
        .unwrap_or(false)
}

fn lifetime(how: Allow) -> Lifetime {
    match how {
        Allow::OneHour => Lifetime::from_now(now(), 3600),
        Allow::Always => Lifetime::Always,
    }
}

/// Where an app is installed, when that is not the owner's own space.
fn place(user: u32) -> Option<Sentence> {
    (user != 0).then(|| sentence!("User {number}", number = user))
}

/// A computer that gave no name.
fn unnamed(key: &PeerKey) -> String {
    key.to_string()[..8].to_owned()
}

impl Bridge {
    /// Switch the host on, have the other phones reached from its endpoint, and, when the person chose to keep it running,
    /// start the service that holds it with the window closed. Whether an ADB port was found.
    fn host_up(&self) -> Result<bool, Sentence> {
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
        let api = match event.detail.as_str() {
            "shizuku" => "Shizuku",
            "stellar" => "Stellar",
            "athena" => "Athena",
            other => other,
        };
        let (tone, what) = match event.kind {
            Kind::Attach => (Tone::Good, sentence!("Attached via {api}", api = api)),
            Kind::Ask => (
                Tone::Warn,
                match (waiting, api.is_empty()) {
                    (true, true) => sentence!("Waiting for approval"),
                    (true, false) => sentence!("Waiting for approval via {api}", api = api),
                    (false, true) => sentence!("Requested access"),
                    (false, false) => sentence!("Requested access via {api}", api = api),
                },
            ),
            Kind::Granted => (Tone::Good, sentence!("Access granted")),
            Kind::DeniedByUser => (Tone::Bad, sentence!("Access refused by you")),
            Kind::Run => (Tone::Good, sentence!("Ran a command")),
            Kind::Call => (Tone::Good, sentence!("Called a system service")),
            Kind::Service => (Tone::Good, sentence!("Started its own service")),
            Kind::Permission => (Tone::Warn, sentence!("Changed an app's permission")),
            Kind::Blocked => (Tone::Warn, sentence!("Call blocked: no active permission")),
            Kind::Unsupported => (
                Tone::Warn,
                sentence!("Asked for what Athena does not offer"),
            ),
            Kind::Error => (Tone::Bad, sentence!("Failed")),
        };
        // That of the first ones is said already.
        let said = matches!(
            event.kind,
            Kind::Attach | Kind::Ask | Kind::Granted | Kind::DeniedByUser
        );
        let detail = (!said && !event.detail.is_empty()).then(|| Said::from(&event.detail));
        let who = match Principal::from_app_id(&event.who) {
            Ok(Principal::App { user, package, .. }) => self.app_label(user, &package),
            _ => event.who.clone(),
        };
        ActivityRow {
            tone,
            what,
            who: who.into(),
            detail,
            when: view::ago(event.at),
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
    fn pick(&self, reply: athena_ui::FontReply) -> Result<(), Sentence> {
        let title = sentence!("Choose a terminal font");
        let title = title.said_in(self.languages.words());
        (self.activity).pick_file(reply, athena_app::terminal_font::LIMIT, &title)
    }

    fn saved(&self) -> Option<Vec<u8>> {
        athena_app::terminal_font::saved(self.owner.home())
    }

    fn save(&self, bytes: &[u8]) -> Result<(), Sentence> {
        athena_app::terminal_font::save(self.owner.home(), bytes)
    }
}

impl Backend for Bridge {
    fn extensions(&self) -> Option<&dyn athena_ui::extensions::Extensions> {
        Some(&self.extensions)
    }
    fn fonts(&self) -> Option<&dyn athena_ui::FontPicker> {
        Some(self)
    }
    fn identity(&self) -> String {
        self.owner.identity().to_string()
    }

    fn host_on(&self) -> bool {
        self.owner.is_running()
    }

    fn set_host(&self, on: bool) -> Result<(), Sentence> {
        // Kept first: a host turned off in an emergency stays off, also when Athena starts again, until turned on here.
        self.owner.set_turned_off(!on)?;
        if !on {
            self.owner.stop();
            connections::endpoint_changed();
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
        Some(view::network_choices(self.owner.settings()))
    }

    fn set_network(&self, choices: &NetworkChoices) -> Result<bool, Sentence> {
        let choices = view::chosen_network(choices)?;
        // The other phones are reached from the host's endpoint: they let go of the old one, and take the new one.
        self.owner.set_network(&choices, || {
            connections::endpoint_changed();
            if let Some(desk) = &self.desk {
                desk.endpoint_changed();
            }
        })
    }

    fn devices(&self) -> Vec<DeviceRow> {
        let always = sentence!("Until revoked");
        view::device_rows(self.owner.permissions(), &always, unnamed)
    }

    fn revoke_device(&self, device: &DeviceId) -> Result<(), Sentence> {
        view::revoke_device(self.owner.permissions(), device)
    }

    fn device_requests(&self) -> Vec<DeviceRequest> {
        view::device_requests(self.owner.permissions())
    }

    fn answer_pairing(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), Sentence> {
        view::answer_pairing(self.owner.permissions(), device, sequence)
    }

    fn apps(&self) -> Vec<AppRow> {
        let permissions = self.owner.permissions();
        let now = now();
        let always = sentence!("Until revoked");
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
                    left: view::left(seconds, &always),
                    always: seconds.is_none(),
                    seconds_left: seconds,
                    since: grant.granted_at,
                })
            })
            .collect()
    }

    fn revoke_app(&self, app: &AppId) -> Result<(), Sentence> {
        let principal = Principal::from_app_id(&app.0)?;
        self.owner
            .permissions()
            .revoke_principal(&principal)
            .map(|_| ())
            .map_err(Sentence::quoted)
    }

    fn app_links(&self) -> Vec<AppLinkRow> {
        let phones = athena_app::phones::Phones::new(self.owner.home());
        let permissions = self.owner.permissions();
        let opened = athena_app::app_links::named(permissions, &phones);
        let offered = athena_app::app_links::inward(permissions, &phones);
        let everywhere = permissions.apps_everywhere().into_iter().filter_map(|one| {
            let Principal::App { user, package, .. } = &one.app else {
                return None;
            };
            Some(AppLinkRow {
                app: AppId(one.app.app_id()?),
                label: self.app_label(*user, package),
                package: package.clone(),
                device: String::new(),
                device_name: String::new(),
                service: one.service.to_string(),
                offered: false,
                everywhere: true,
            })
        });
        let single = (opened.into_iter().map(|row| (row, false)))
            .chain(offered.into_iter().map(|row| (row, true)))
            .filter_map(|((link, device_name), offered)| {
                let id = link.app.app_id()?;
                let Principal::App { user, package, .. } = &link.app else {
                    return None;
                };
                Some(AppLinkRow {
                    app: AppId(id),
                    label: self.app_label(*user, package),
                    package: package.clone(),
                    device: link.device.to_string(),
                    device_name,
                    service: link.service.to_string(),
                    offered,
                    everywhere: false,
                })
            });
        everywhere.chain(single).collect()
    }

    fn revoke_app_link(&self, link: &AppLinkRow) -> Result<(), Sentence> {
        let app = Principal::from_app_id(&link.app.0)?;
        let service = link.service.parse().map_err(Sentence::quoted)?;
        let permissions = self.owner.permissions();
        if link.everywhere {
            let denied = permissions.deny_app_everywhere(&app, &service);
            return denied.map(|_| ()).map_err(Sentence::quoted);
        }
        let device = link.device.parse()?;
        let denied = match link.offered {
            true => permissions.deny_service(&Principal::peer(device), &service),
            false => permissions.deny_app_link(&app, &device, &service),
        };
        denied.map(|_| ()).map_err(Sentence::quoted)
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

    fn allow_app(&self, app: &AppId, how: Allow) -> Result<(), Sentence> {
        let principal = Principal::from_app_id(&app.0)?;
        if self.owner.answer_app(&principal, Some(lifetime(how)))? {
            Ok(())
        } else {
            Err(sentence!("This request has already ended."))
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
            let Principal::Peer { key } = &entry.principal else {
                continue;
            };
            let (tone, what) = match entry.outcome {
                Outcome::Allowed => (Tone::Good, sentence!("Connected")),
                Outcome::Denied(_) => {
                    (Tone::Warn, sentence!("Connection blocked: no active grant"))
                }
                Outcome::Waiting => continue,
                Outcome::Cut => (Tone::Bad, sentence!("Cut off")),
            };
            let name = view::card_name(permissions, &entry.principal);
            let row = ActivityRow {
                tone,
                what,
                who: name.unwrap_or_else(|| unnamed(key)).into(),
                detail: None,
                when: view::ago(entry.at),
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

    fn copy(&self, text: &str) -> Result<(), Sentence> {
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

    fn set_appearance(&self, appearance: Appearance) -> Result<(), Sentence> {
        self.owner.settings().set("appearance", &appearance.id())
    }

    fn accent(&self) -> Accent {
        self.owner
            .settings()
            .get("accent")
            .and_then(|id| Accent::from_id(&id))
            .unwrap_or_default()
    }

    fn set_accent(&self, accent: Accent) -> Result<(), Sentence> {
        self.owner.settings().set("accent", &accent.id())
    }

    fn flag(&self, flag: Flag) -> bool {
        flag_value(&self.owner, flag)
    }

    fn set_flag(&self, flag: Flag, on: bool) -> Result<(), Sentence> {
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

    fn set_preference(&self, name: &str, value: &str) -> Result<(), Sentence> {
        self.owner.settings().set(&format!("ui.{name}"), value)
    }

    fn open_url(&self, url: &str) -> Result<(), Sentence> {
        self.activity.open_url(url)
    }

    /// The phone may have been given another language since this was asked last.
    fn words(&self) -> Words {
        if let Some(device) = self.activity.language() {
            self.languages.set_device(Language::from_locale(&device));
        }
        self.languages.words()
    }

    fn failures(&self) -> Option<Failures> {
        let endings = self.activity.endings().unwrap_or_default();
        Some(Failures {
            rows: view::failure_rows(&self.kept),
            endings: view::ending_rows(&endings),
            ..Default::default()
        })
    }

    fn failure(&self, step: FailureStep) -> Result<(), Sentence> {
        match step {
            FailureStep::Forget => self.kept.delete().map(drop).map_err(Sentence::quoted),
            FailureStep::Capture(_) => Err(sentence!("Not on this system")),
        }
    }

    fn failure_text(&self, name: &str) -> Result<String, Sentence> {
        self.kept.read(name).map_err(Sentence::quoted)
    }

    fn watchdog(&self) -> Option<Arc<incidents::Watchdog>> {
        Some(crash::watchdog(self.kept.clone()))
    }

    fn updates(&self) -> Option<Updates> {
        Some(view::update_choices(&self.updates))
    }

    fn update(&self, step: UpdateStep) -> Result<(), Sentence> {
        view::update_step(&self.updates, step)
    }

    fn languages(&self) -> Option<LanguageChoices> {
        Some(view::language_choices(&self.languages))
    }

    fn language(&self, step: LanguageStep) -> Result<(), Sentence> {
        if step != LanguageStep::Pick {
            return view::language_step(&self.languages, step);
        }
        let (reply, chosen) = tokio::sync::oneshot::channel();
        let title = sentence!("Choose a language file");
        let title = title.said_in(self.languages.words());
        (self.activity).pick_file(reply, athena_api::languages::MAX_FILE_BYTES, &title)?;
        let languages = self.languages.clone();
        phones::runtime().spawn(async move {
            // What is wrong with it is said where languages are chosen.
            let _ = match chosen.await {
                Ok(Ok(Some(file))) => languages.add(&file),
                Ok(Err(why)) => languages.refuse(why),
                _ => Ok(()),
            };
        });
        Ok(())
    }

    fn profile_name(&self) -> Option<String> {
        Some(own_profile(&self.owner).name)
    }

    fn profile_face(&self) -> Option<Face> {
        Face::new(profile::SIDE, own_profile(&self.owner).picture?)
    }

    fn set_profile_name(&self, name: &str) -> Result<(), Sentence> {
        Profile::set_name(self.owner.home(), name)?;
        refresh_card(&self.owner);
        Ok(())
    }

    fn choose_profile_picture(&self) -> Result<(), Sentence> {
        self.activity.pick_picture()
    }

    fn clear_profile_picture(&self) -> Result<(), Sentence> {
        Profile::clear_picture(self.owner.home())?;
        refresh_card(&self.owner);
        Ok(())
    }

    fn reset_identity(&self) -> Result<(), Sentence> {
        if self.owner.reset_identity()? {
            // The host was on: it comes back with the new key, and its notification with the new line.
            self.set_host(true)?;
        }
        connections::endpoint_changed();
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

    fn stop_service(&self) -> Result<(), Sentence> {
        self.activity.stop_service()
    }

    fn start_service(&self, method: StartMethod) -> Result<(), Sentence> {
        let name = match method {
            StartMethod::Wireless => "wireless",
            StartMethod::Root => "root",
            StartMethod::Restart => "restart",
        };
        if self.activity.start_service(name)? {
            Ok(())
        } else {
            Err(sentence!("A start is already running."))
        }
    }

    fn service_starting(&self) -> bool {
        self.activity.service_starting()
    }

    fn start_progress(&self) -> Option<Sentence> {
        self.activity.start_progress().map(Sentence::quoted)
    }

    fn adb_paired(&self) -> bool {
        start::paired(&self.owner)
    }

    fn root_available(&self) -> bool {
        self.activity.root_available()
    }

    fn begin_pairing(&self) -> Result<(), Sentence> {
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

    fn configure_wireless_restore(&self) -> Result<(), Sentence> {
        self.activity.configure_wireless_restore()
    }

    fn overlay_allowed(&self) -> Option<bool> {
        Some(self.activity.overlay_allowed())
    }

    fn open_overlay_settings(&self) -> Result<(), Sentence> {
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

    fn open_battery_settings(&self) -> Result<(), Sentence> {
        self.activity.open_battery_settings()
    }

    fn held_still(&self) -> Option<std::time::Duration> {
        self.owner.held_still().map(|held| held.longest)
    }

    fn open_battery_manager(&self) -> Result<(), Sentence> {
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

    fn stop_rivals(&self) -> Result<u32, Sentence> {
        self.activity
            .stop_rivals()
            .map(|count| u32::try_from(count).unwrap_or(0))
    }

    fn open_manager(&self, package: &str) -> Result<(), Sentence> {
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
    let kept = crash::install(&directory);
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
        Ok(desk) => {
            let desk = Arc::new(desk);
            connections::set_window(&desk);
            Some(desk)
        }
        Err(error) => {
            log::error!("desk: {error}");
            None
        }
    };
    let languages = match shared_languages(&directory) {
        Ok(languages) => languages,
        Err(error) => {
            log::error!("languages: {error}");
            return;
        }
    };
    let extensions = extensions::shelf(&owner, &languages, &activity, desk.as_ref());
    let updates = updates::shared(&owner, &activity);
    let bridge = Arc::new(Bridge {
        owner,
        languages,
        updates,
        extensions,
        activity,
        icons: Default::default(),
        desk,
        kept,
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
