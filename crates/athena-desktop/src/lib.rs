//! Athena on a computer, in two processes. The background service (`athena-daemon`) holds this computer's host and the
//! phones it reaches: [`Window`] answers the interface (`athena_ui::desktop`) there, from a [`Desk`] (`athena_app::desk`),
//! the same library the `athena` command line uses. The window (`athena-desktop`) only shows it: a [`remote::Remote`]
//! asks the service over its socket ([`ipc`]), so that closing the window leaves the host running.
use athena_api::card::PICTURE_SIDE;
pub mod demo;
pub mod diagnostics;
pub mod ipc;
pub mod remote;
#[cfg(target_os = "linux")]
pub mod sleep;
mod startup;
pub mod system_theme;

use athena_app::{
    desk::{Desk, LinkState, PairingState, Presence, Tone},
    network::Choices,
    owner::Owner,
    picture,
};
use athena_core::{PeerKey, Principal};
use athena_net::{Permissions, permissions::now};
use athena_ui::{
    Accent, Appearance, DeviceId, DeviceRequest, DeviceRow, Face, NetworkChoices,
    desktop::{
        ConsoleItem, DesktopBackend, DevicePresence, LineTone, NearbyItem, PhoneItem, PhoneLink,
        PhonePairing, RunItem,
    },
};
use std::{path::Path, sync::Arc};
use tokio::runtime::Runtime;

/// A moment, in seconds since the epoch, as "2 min ago".
fn ago(at: u64) -> String {
    if at == 0 {
        return "never".to_owned();
    }
    let seconds = now().saturating_sub(at);
    match seconds {
        0..=4 => "just now".to_owned(),
        5..=59 => format!("{seconds} s ago"),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

fn console_items(lines: Vec<athena_app::desk::ConsoleLine>) -> Vec<ConsoleItem> {
    lines
        .into_iter()
        .map(|line| ConsoleItem {
            when: ago(line.at),
            tone: match line.tone {
                Tone::Info => LineTone::Info,
                Tone::Good => LineTone::Good,
                Tone::Warn => LineTone::Warn,
                Tone::Bad => LineTone::Bad,
                Tone::Log => LineTone::Log,
            },
            text: line.text,
        })
        .collect()
}

/// How a paired device's presence reads in the window.
pub fn presence_item(presence: Presence) -> DevicePresence {
    match presence {
        Presence::Online => DevicePresence::Online,
        Presence::Sleeping => DevicePresence::Sleeping,
        Presence::Offline => DevicePresence::Offline,
    }
}

/// Everything the window shows, answered in the background service.
pub struct Window {
    desk: Desk,
    /// This computer's host: what lets a paired device run commands here. `None` where only phones are reached.
    owner: Option<Arc<Owner>>,
}

/// Switch `owner`'s host on, saying this computer's name and picture to whoever pairs, and have `desk` go out from its
/// endpoint.
pub fn start_host(owner: &Owner, desk: &Desk) -> Result<(), String> {
    owner.permissions().set_own_card(desk.profile().card());
    owner.start()?;
    desk.endpoint_changed();
    Ok(())
}

impl Window {
    pub fn new(desk: Desk, runtime: &Runtime) -> Self {
        Window::hosting(desk, None, runtime)
    }

    /// The service that also drives this computer's host, `owner`: its switch, the devices that ask to pair, and the ones
    /// paired.
    pub fn hosting(desk: Desk, owner: Option<Arc<Owner>>, runtime: &Runtime) -> Self {
        if let Some(owner) = &owner {
            // A device that asks to pair, or a pairing that ended, is shown at once.
            let mut changes = owner.permissions().subscribe();
            let wake = desk.clone();
            runtime.spawn(async move {
                while changes.changed().await.is_ok() {
                    wake.wake();
                }
            });
        }
        Window { desk, owner }
    }

    /// Make the picture at `path` this computer's, as the window chose it; what went wrong is also said in the console.
    pub fn set_profile_picture(&self, path: &Path) -> Result<(), String> {
        let result = self.desk.set_picture(path);
        match &result {
            Ok(()) => self.refresh_card(),
            Err(words) => self.desk.say(Tone::Bad, words.clone()),
        }
        result
    }

    /// Ask the device `key` to wear the picture at `path`, as the window chose it; what went wrong is also said in the
    /// console.
    pub fn set_phone_picture(&self, key: &str, path: &Path) -> Result<(), String> {
        let result = self.desk.set_phone_picture(key, Some(path));
        if let Err(words) = &result {
            self.desk.say(Tone::Bad, words.clone());
        }
        result
    }

    /// The desk: what the service keeps running after the window is closed.
    pub fn desk(&self) -> &Desk {
        &self.desk
    }

    pub(crate) fn runs_for(&self, target: Option<&str>) -> Vec<RunItem> {
        self.desk
            .runs_for(target)
            .into_iter()
            .map(|run| RunItem {
                id: run.id,
                phone: run.phone,
                line: run.line,
                output: run.output,
                running: run.running,
                code: run.code,
                cut: run.cut,
            })
            .collect()
    }

    fn permissions(&self) -> Result<&Permissions, String> {
        self.owner
            .as_deref()
            .map(Owner::permissions)
            .ok_or_else(|| "This window does not host.".to_owned())
    }

    /// Say this computer's name and picture as they are now to whoever pairs, and on the network while the host runs.
    fn refresh_card(&self) {
        if let Some(owner) = &self.owner {
            owner.permissions().set_own_card(self.desk.profile().card());
            owner.announce_again();
        }
    }
}

/// What a device is called here: the name it gave, else the start of its key.
fn name_of(permissions: &Permissions, principal: &Principal) -> String {
    permissions.card(principal).map_or_else(
        || match principal {
            Principal::Peer { key } => format!("Device {}", &key.to_string()[..8]),
            other => other.to_string(),
        },
        |card| card.name,
    )
}

/// The picture a device sent about itself.
fn face_of(permissions: &Permissions, principal: &Principal) -> Option<Face> {
    let pixels = permissions.card(principal)?.pixels()?;
    Face::new(PICTURE_SIDE, pixels)
}

fn left(seconds: Option<u64>) -> String {
    match seconds {
        None => "Until unpaired".to_owned(),
        Some(s) if s >= 3600 => format!("{} h left", s / 3600),
        Some(s) if s >= 60 => format!("{} min left", s / 60),
        Some(s) => format!("{s} s left"),
    }
}

/// The desktop's dark or light preference, followed on `runtime`. The first answer is waited for briefly, so that the
/// window does not open in the wrong colours and then change.
pub fn desktop_theme(runtime: &Runtime) -> tokio::sync::watch::Receiver<Option<bool>> {
    let mut theme = system_theme::watch(runtime.handle());
    runtime.block_on(async {
        let _ = tokio::time::timeout(std::time::Duration::from_millis(600), theme.changed()).await;
    });
    theme
}

impl DesktopBackend for Window {
    fn identity(&self) -> String {
        self.desk.identity()
    }

    fn appearance(&self) -> Appearance {
        self.desk
            .settings()
            .get("appearance")
            .and_then(|id| Appearance::from_id(&id))
            .unwrap_or_default()
    }

    fn set_appearance(&self, appearance: Appearance) -> Result<(), String> {
        self.desk.settings().set("appearance", appearance.id())
    }

    fn accent(&self) -> Accent {
        self.desk
            .settings()
            .get("accent")
            .and_then(|id| Accent::from_id(&id))
            .unwrap_or_default()
    }

    fn set_accent(&self, accent: Accent) -> Result<(), String> {
        self.desk.settings().set("accent", &accent.id())
    }

    fn preference(&self, name: &str) -> Option<String> {
        self.desk.settings().get(&format!("ui.{name}"))
    }

    fn set_preference(&self, name: &str, value: &str) -> Result<(), String> {
        self.desk.settings().set(&format!("ui.{name}"), value)
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("the browser could not be opened: {e}"))
    }

    fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.desk.changes()
    }

    fn profile_name(&self) -> String {
        self.desk.profile().name
    }

    fn profile_face(&self) -> Option<Face> {
        Face::new(picture::SIDE, self.desk.profile().picture?)
    }

    fn set_profile_name(&self, name: &str) -> Result<(), String> {
        self.desk.set_name(name)?;
        self.refresh_card();
        Ok(())
    }

    /// The service has no screen: the window asks for the file and sends its path ([`Window::set_profile_picture`]).
    fn choose_profile_picture(&self) {}

    fn clear_profile_picture(&self) -> Result<(), String> {
        self.desk.clear_picture()?;
        self.refresh_card();
        Ok(())
    }

    fn reset_identity(&self) -> Result<(), String> {
        let Some(owner) = &self.owner else {
            return self.desk.reset_identity();
        };
        // One key for the host and the desk: the owner makes the new one, the desk takes it, the host comes back with it.
        let was_running = owner.reset_identity()?;
        self.desk.identity_replaced()?;
        if was_running {
            start_host(owner, &self.desk)?;
        }
        Ok(())
    }

    fn phones(&self) -> Vec<PhoneItem> {
        let target = self.desk.target();
        self.desk
            .phones()
            .into_iter()
            .map(|view| PhoneItem {
                face: view
                    .phone
                    .pixels()
                    .and_then(|pixels| Face::new(PICTURE_SIDE, pixels)),
                target: target.as_deref() == Some(view.phone.key.as_str()),
                seen: if view.phone.seen == 0 {
                    "never reached".to_owned()
                } else {
                    format!("reached {}", ago(view.phone.seen))
                },
                link: match view.state {
                    LinkState::Off => PhoneLink::Off,
                    LinkState::Opening(words) => PhoneLink::Opening(words),
                    LinkState::Open { serial, .. } => PhoneLink::Open { serial },
                    LinkState::Failed(words) => PhoneLink::Failed(words),
                },
                paired: view.phone.paired,
                presence: view.presence.map(presence_item),
                pairing: view.pairing.map(|pairing| match pairing {
                    PairingState::Asking => PhonePairing::Asking,
                    PairingState::Choose { numbers } => PhonePairing::Choose(numbers),
                    PairingState::Answered => PhonePairing::Answered,
                }),
                here: view.here,
                computer: self.desk.is_computer(&view.phone.key),
                key: view.phone.key,
                name: view.phone.name,
            })
            .collect()
    }

    fn add_phone(&self, code: &str) -> Result<(), String> {
        self.desk.add_phone(code).map(|_| ())
    }

    fn connect(&self, key: &str) {
        self.desk.connect(key);
    }

    fn disconnect(&self, key: &str) {
        self.desk.disconnect(key);
    }

    fn pair(&self, key: &str) {
        self.desk.pair(key);
    }

    fn answer_pairing(&self, key: &str, sequence: Option<Vec<u8>>) {
        self.desk.answer_pairing(key, sequence);
    }

    fn forget(&self, key: &str) -> Result<(), String> {
        self.desk.forget_phone(key)
    }

    fn rename(&self, key: &str, name: &str) -> Result<(), String> {
        self.desk.rename_phone(key, name)
    }

    /// The service has no screen: the window asks for the file and sends its path ([`Window::set_phone_picture`]).
    fn choose_phone_picture(&self, _key: &str) {}

    fn clear_phone_picture(&self, key: &str) -> Result<(), String> {
        self.desk.set_phone_picture(key, None)
    }

    fn set_target(&self, key: &str) {
        self.desk.set_target(key);
    }

    fn run(&self, line: &str) -> Result<(), String> {
        self.desk.run(line)
    }

    fn stop_run(&self, id: u64) {
        self.desk.stop_run(id);
    }

    fn runs(&self) -> Vec<RunItem> {
        self.runs_for(self.desk.target().as_deref())
    }

    fn clear_runs(&self) {
        self.desk.clear_runs();
    }

    fn console(&self) -> Vec<ConsoleItem> {
        console_items(self.desk.console())
    }

    fn clear_console(&self) {
        self.desk.clear_console();
    }

    fn logcat(&self) -> Option<String> {
        self.desk.logcat()
    }

    fn set_logcat(&self, key: Option<String>) -> Result<(), String> {
        self.desk.set_logcat(key)
    }

    fn log(&self) -> Vec<ConsoleItem> {
        console_items(self.desk.log())
    }

    fn clear_log(&self) {
        self.desk.clear_log();
    }

    fn nearby(&self) -> Vec<NearbyItem> {
        nearby_items(self.desk.nearby())
    }

    fn add_nearby(&self, key: &str) -> Result<(), String> {
        self.desk.add_found(key).map(|_| ())
    }

    fn host_on(&self) -> bool {
        self.owner.as_ref().is_some_and(|owner| owner.is_running())
    }

    fn set_host(&self, on: bool) -> Result<(), String> {
        let owner = self.owner.as_ref().ok_or("This window does not host.")?;
        // Kept first: a host turned off in an emergency stays off even if what follows fails.
        owner.set_turned_off(!on)?;
        if on {
            start_host(owner, &self.desk)?;
        } else {
            owner.stop();
            self.desk.endpoint_changed();
        }
        self.desk.say(
            Tone::Info,
            if on {
                "This computer's host is on: devices beside it can pair, paired ones run commands here".to_owned()
            } else {
                "This computer's host is off".to_owned()
            },
        );
        Ok(())
    }

    fn endpoints(&self) -> Vec<String> {
        self.owner
            .as_ref()
            .map(|owner| owner.endpoints().iter().map(ToString::to_string).collect())
            .unwrap_or_default()
    }

    fn network(&self) -> Option<NetworkChoices> {
        // Choices that cannot be read are shown as none made; switching the host on says what is wrong with them.
        let choices = Choices::read(self.desk.settings()).unwrap_or_default();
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
        let Some(owner) = &self.owner else {
            // Nothing hosts here: the choice is kept for what goes out to the phones.
            choices.save(self.desk.settings())?;
            self.desk.endpoint_changed();
            return Ok(false);
        };
        // The phones are reached from the host's endpoint: they let go of the old one, and take the new one.
        let restarted = owner.set_network(&choices, || self.desk.endpoint_changed())?;
        if restarted {
            self.desk.say(
                Tone::Info,
                "This computer's host started again on the network you chose".to_owned(),
            );
        }
        Ok(restarted)
    }

    fn guests(&self) -> Vec<DeviceRow> {
        let Ok(permissions) = self.permissions() else {
            return Vec::new();
        };
        let now = now();
        permissions
            .list()
            .into_iter()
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

    fn unpair_guest(&self, device: &DeviceId) -> Result<(), String> {
        let key: PeerKey = device.0.parse()?;
        self.permissions()?
            .revoke_principal(&Principal::peer(key))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn guest_requests(&self) -> Vec<DeviceRequest> {
        let Ok(permissions) = self.permissions() else {
            return Vec::new();
        };
        permissions
            .pairings()
            .into_iter()
            .filter_map(|pairing| match &pairing.principal {
                Principal::Peer { key } => Some(DeviceRequest {
                    key: key.to_string(),
                    id: DeviceId(key.to_string()),
                    numbers: pairing.numbers.clone(),
                    name: permissions.card(&pairing.principal).map(|card| card.name),
                    face: face_of(permissions, &pairing.principal),
                }),
                _ => None,
            })
            .collect()
    }

    fn answer_guest(&self, device: &DeviceId, sequence: Option<Vec<u8>>) -> Result<(), String> {
        let key: PeerKey = device.0.parse()?;
        if self
            .permissions()?
            .answer_pairing(&Principal::peer(key), sequence)
        {
            Ok(())
        } else {
            Err("That pairing has ended: pair again from the other device.".into())
        }
    }
}

/// The devices found on the network as the window lists them: the first address a person reads, the rest counted.
pub fn nearby_items(found: Vec<athena_net::discovery::Found>) -> Vec<NearbyItem> {
    found
        .into_iter()
        .map(|device| NearbyItem {
            key: device.key.to_string(),
            name: device.name,
            address: match device.addrs.as_slice() {
                [] => String::new(),
                [one] => one.to_string(),
                [first, rest @ ..] => format!("{first} +{}", rest.len()),
            },
        })
        .collect()
}
