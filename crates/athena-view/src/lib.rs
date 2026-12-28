//! What Athena's state looks like on screen: the rows of `athena_ui` made from a [`Desk`], from [`Permissions`] and from the
//! network [`Choices`]. A computer's service and a phone answer the same interface, and answer it from here.
pub mod announce;
pub mod extensions;

use athena_api::card::PICTURE_SIDE;
use athena_api::{Sentence, languages::Language, sentence};
pub use athena_app::ago;
use athena_app::{
    desk::{ConsoleLine, Desk, LinkState, PairingState, Presence, RunView, Tone},
    failures,
    languages::Languages,
    network::Choices,
    settings::Settings,
    updates::Updates,
};
use athena_core::{PeerKey, Principal};
use athena_net::{Permissions, discovery::Found, permissions::now};
use athena_ui::{
    DeviceId, DeviceRequest, DeviceRow, EndingRow, Face, FailureRow, LanguageChoices, LanguageRow,
    LanguageStep, NetworkChoices, UpdateStage, UpdateStep,
    desktop::{
        ConsoleItem, DevicePresence, LineTone, NearbyItem, PhoneItem, PhoneLink, PhonePairing,
        RunItem,
    },
};

/// What was kept in `folder` of the times Athena failed, newest first. A folder that cannot be read has nothing to show.
pub fn failure_rows(folder: &incidents::Folder) -> Vec<FailureRow> {
    let row = |report: incidents::Report| FailureRow {
        what: failures::what(&report),
        when: ago(report.at / 1000),
        size: failures::size(&report),
        text: report.text,
        name: report.name,
    };
    folder
        .reports()
        .unwrap_or_default()
        .into_iter()
        .map(row)
        .collect()
}

/// How Android says Athena ended, newest first (see [`failures::endings`]).
pub fn ending_rows(told: &str) -> Vec<EndingRow> {
    let row = |ending: failures::Ending| EndingRow {
        what: ending.what,
        when: ago(ending.at),
        detail: ending.detail,
    };
    failures::endings(told).into_iter().map(row).collect()
}

/// How long a permission still holds; `always` says it for one with no end.
pub fn left(seconds: Option<u64>, always: &Sentence) -> Sentence {
    match seconds {
        None => always.clone(),
        Some(s) if s >= 3600 => sentence!("{count} h left", "{count} h left", count = s / 3600),
        Some(s) if s >= 60 => sentence!("{count} min left", "{count} min left", count = s / 60),
        Some(s) => sentence!("{count} s left", "{count} s left", count = s),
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
    always: &Sentence,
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
pub fn revoke_device(permissions: &Permissions, device: &DeviceId) -> Result<(), Sentence> {
    let key: PeerKey = device.0.parse()?;
    permissions
        .revoke_principal(&Principal::peer(key))
        .map(|_| ())
        .map_err(Sentence::quoted)
}

/// Give the pairing with `device` the sequence its person tapped here; `None` cancels it.
pub fn answer_pairing(
    permissions: &Permissions,
    device: &DeviceId,
    sequence: Option<Vec<u8>>,
) -> Result<(), Sentence> {
    let key: PeerKey = device.0.parse()?;
    permissions
        .answer_pairing(&Principal::peer(key), sequence)
        .then_some(())
        .ok_or(sentence!(
            "That pairing has ended: pair again from the other device."
        ))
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
pub fn chosen_network(choices: &NetworkChoices) -> Result<Choices, Sentence> {
    Choices::parse(
        &choices.reach,
        &choices.relay,
        &choices.listen,
        choices.discoverable,
    )
}

/// The languages, as the settings show them.
pub fn language_choices(languages: &Languages) -> LanguageChoices {
    let state = languages.state();
    let percent = |translated: u32| match state.sentences {
        // Nobody said how many there are.
        0 => 100,
        all => (u64::from(translated) * 100 / u64::from(all)).min(100) as u8,
    };
    LanguageChoices {
        chosen: state.chosen.map(|language| language.tag().to_owned()),
        shown: state.shown.tag().to_owned(),
        rows: state
            .choices
            .iter()
            .map(|choice| LanguageRow {
                tag: choice.about.language.tag().to_owned(),
                name: choice.about.name.clone(),
                percent: percent(choice.about.translated),
                machine: choice.about.machine,
                here: choice.here,
                added: choice.added,
                coming: choice.coming,
            })
            .collect(),
        fetching: state.fetching,
        failed: state.failed,
        share: Languages::share(),
    }
}

/// Does `step` for the person. A file is chosen by whoever has a window, and given on its own.
pub fn language_step(languages: &Languages, step: LanguageStep) -> Result<(), Sentence> {
    let parse =
        |tag: &str| Language::parse(tag).map_err(|_| sentence!("{tag} is no language.", tag = tag));
    match step {
        LanguageStep::Use(tag) => languages.choose(tag.as_deref().map(parse).transpose()?),
        LanguageStep::Look => {
            languages.look();
            Ok(())
        }
        LanguageStep::Pick => Ok(()),
        LanguageStep::Fetch(tag) => {
            languages.order(parse(&tag)?);
            Ok(())
        }
        LanguageStep::Remove(tag) => languages.remove(parse(&tag)?),
    }
}

/// A newer Athena, as the settings show it.
pub fn update_choices(updates: &Updates) -> athena_ui::Updates {
    use athena_app::updates::Stage;
    let state = updates.state();
    let name = |build: athena_app::updates::Build| build.to_string();
    athena_ui::Updates {
        running: state.running,
        daily: state.daily,
        early: state.early,
        alone: state.alone,
        stage: match state.stage {
            Stage::Elsewhere(why) => UpdateStage::Elsewhere(why),
            Stage::None => UpdateStage::None,
            Stage::Looking => UpdateStage::Looking,
            Stage::There {
                build,
                page,
                by_hand,
            } => UpdateStage::There {
                name: name(build),
                page,
                by_hand,
            },
            Stage::Coming(build, percent) => UpdateStage::Coming {
                name: name(build),
                percent,
            },
            Stage::Given(build) => UpdateStage::Given { name: name(build) },
            Stage::InPlace(build) => UpdateStage::InPlace { name: name(build) },
            Stage::Failed(why) => UpdateStage::Failed(why),
        },
    }
}

/// Does `step` for the person. Who shows the window starts it again.
pub fn update_step(updates: &Updates, step: UpdateStep) -> Result<(), Sentence> {
    match step {
        UpdateStep::Look => updates.look(),
        UpdateStep::Install => updates.install(),
        UpdateStep::Daily(on) => return updates.set_daily(on),
        UpdateStep::Early(on) => return updates.set_early(on),
        UpdateStep::Alone(on) => return updates.set_alone(on),
        UpdateStep::Restart => {}
    }
    Ok(())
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
            seen: match view.phone.seen {
                0 => sentence!("never reached"),
                at => sentence!("reached {when}", when = ago(at)),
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
