//! What Athena's state looks like on screen: the rows of `athena_ui` made from a [`Desk`], from [`Permissions`] and from the
//! network [`Choices`]. A computer's service and a phone answer the same interface, and answer it from here.
use athena_api::card::PICTURE_SIDE;
use athena_app::{
    desk::{ConsoleLine, Desk, LinkState, PairingState, Presence, RunView, Tone},
    network::Choices,
    settings::Settings,
};
use athena_core::{PeerKey, Principal};
use athena_net::{Permissions, discovery::Found, permissions::now};
use athena_ui::{
    DeviceId, DeviceRequest, DeviceRow, Face, NetworkChoices,
    desktop::{
        ConsoleItem, DevicePresence, LineTone, NearbyItem, PhoneItem, PhoneLink, PhonePairing,
        RunItem,
    },
};

/// A moment, in seconds since the epoch, as "2 min ago".
pub fn ago(at: u64) -> String {
    let seconds = now().saturating_sub(at);
    match seconds {
        _ if at == 0 => "never".to_owned(),
        0..=4 => "just now".to_owned(),
        5..=59 => format!("{seconds} s ago"),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

/// How long a permission still holds; `always` says it for one with no end.
pub fn left(seconds: Option<u64>, always: &str) -> String {
    match seconds {
        None => always.to_owned(),
        Some(s) if s >= 3600 => format!("{} h left", s / 3600),
        Some(s) if s >= 60 => format!("{} min left", s / 60),
        Some(s) => format!("{s} s left"),
    }
}

/// The picture a device sent about itself.
pub fn face_of(permissions: &Permissions, principal: &Principal) -> Option<Face> {
    Face::new(PICTURE_SIDE, permissions.card(principal)?.pixels()?)
}

/// The name a device gave itself.
pub fn card_name(permissions: &Permissions, principal: &Principal) -> Option<String> {
    permissions.card(principal).map(|card| card.name)
}

/// The devices let in here. `unnamed` names one that gave no name; `always` is said as in [`left`].
pub fn device_rows(
    permissions: &Permissions,
    always: &str,
    unnamed: impl Fn(&PeerKey) -> String,
) -> Vec<DeviceRow> {
    let now = now();
    permissions
        .list()
        .into_iter()
        // A grant whose time is over allows nothing: it is not listed as if it did. The device asks again.
        .filter(|grant| grant.lifetime.holds_at(now))
        .filter_map(|grant| {
            let Principal::Peer { key } = &grant.principal else {
                return None;
            };
            let seconds = permissions.seconds_left(&grant.principal, grant.capability);
            Some(DeviceRow {
                id: DeviceId(key.to_string()),
                who: card_name(permissions, &grant.principal).unwrap_or_else(|| unnamed(key)),
                face: face_of(permissions, &grant.principal),
                left: left(seconds, always),
                always: seconds.is_none(),
                seconds_left: seconds,
                since: grant.granted_at,
            })
        })
        .collect()
}

/// The devices that ask to pair now.
pub fn device_requests(permissions: &Permissions) -> Vec<DeviceRequest> {
    permissions
        .pairings()
        .into_iter()
        .filter_map(|pairing| {
            let Principal::Peer { key } = &pairing.principal else {
                return None;
            };
            Some(DeviceRequest {
                key: key.to_string(),
                id: DeviceId(key.to_string()),
                numbers: pairing.numbers.clone(),
                name: card_name(permissions, &pairing.principal),
                face: face_of(permissions, &pairing.principal),
            })
        })
        .collect()
}

/// Take back everything `device` may do here.
pub fn revoke_device(permissions: &Permissions, device: &DeviceId) -> Result<(), String> {
    let key: PeerKey = device.0.parse()?;
    permissions
        .revoke_principal(&Principal::peer(key))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Give the pairing with `device` the sequence its person tapped here; `None` cancels it.
pub fn answer_pairing(
    permissions: &Permissions,
    device: &DeviceId,
    sequence: Option<Vec<u8>>,
) -> Result<(), String> {
    let key: PeerKey = device.0.parse()?;
    permissions
        .answer_pairing(&Principal::peer(key), sequence)
        .then_some(())
        .ok_or_else(|| "That pairing has ended: pair again from the other device.".to_owned())
}

/// The network choices kept in `settings`. Ones that cannot be read are shown as none made: turning the host on says what is
/// wrong with them.
pub fn network_choices(settings: &Settings) -> NetworkChoices {
    let choices = Choices::read(settings).unwrap_or_default();
    NetworkChoices {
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
    }
}

/// The choices made on screen, checked.
pub fn chosen_network(choices: &NetworkChoices) -> Result<Choices, String> {
    Choices::parse(
        &choices.reach,
        &choices.relay,
        &choices.listen,
        choices.discoverable,
    )
}

/// How a paired device's presence reads.
pub fn presence_item(presence: Presence) -> DevicePresence {
    match presence {
        Presence::Online => DevicePresence::Online,
        Presence::Sleeping => DevicePresence::Sleeping,
        Presence::Offline => DevicePresence::Offline,
    }
}

/// The devices `desk` knows.
pub fn phone_items(desk: &Desk) -> Vec<PhoneItem> {
    let target = desk.target();
    desk.phones()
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
            computer: desk.is_computer(&view.phone.key),
            key: view.phone.key,
            name: view.phone.name,
        })
        .collect()
}

/// The devices found on this network and not kept yet.
pub fn nearby_items(found: Vec<Found>) -> Vec<NearbyItem> {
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

/// The commands run in the terminal.
pub fn run_items(runs: Vec<RunView>) -> Vec<RunItem> {
    runs.into_iter()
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

/// The lines of the console, or of a phone's log.
pub fn console_items(lines: Vec<ConsoleLine>) -> Vec<ConsoleItem> {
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
