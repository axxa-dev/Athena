//! What other apps of this phone are answered about its paired devices (`ConnectionsService.java`, `ChooseDeviceActivity.java`).
//! Works with no window and without the privileged service. Who calls was told by the system, never by the caller.
use crate::{phones, shared_owner};
use athena_api::{Sentence, ServiceName, sentence};
use athena_app::{
    app_links::{AppLinks, Choice},
    service_link::{Refusal, Why},
};
use athena_core::{AppLink, PeerKey, Principal};
use std::{
    os::{fd::IntoRawFd, unix::net::UnixStream},
    path::Path,
    sync::{Arc, Mutex, OnceLock, Weak},
};

/// `IAthenaConnections.REFUSED_*`.
const OTHER: i32 = 0;
const NOT_CHOSEN: i32 = 1;
const AWAY: i32 = 2;
const NOT_OFFERED: i32 = 3;
const NOT_RUNNING: i32 = 4;

/// The desk of the window, while there is one: its endpoint is used rather than a second one with the same key.
static WINDOW: Mutex<Weak<phones::PhoneDesk>> = Mutex::new(Weak::new());
static LINKS: OnceLock<Arc<AppLinks>> = OnceLock::new();

pub(crate) fn set_window(desk: &Arc<phones::PhoneDesk>) {
    *WINDOW.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(desk);
}

fn links(directory: &Path) -> Result<Arc<AppLinks>, Sentence> {
    let owner = shared_owner(directory)?;
    let open = || {
        Arc::new(AppLinks::new(owner, || {
            let window = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
            window?.desk().endpoint_now()
        }))
    };
    Ok(LINKS.get_or_init(open).clone())
}

/// The endpoint opened for apps, for the window's desk to go out from.
pub(crate) fn endpoint() -> Option<athena_net::Endpoint> {
    LINKS.get()?.endpoint_now()
}

/// The host started or stopped, or the network or the key is another.
pub(crate) fn endpoint_changed() {
    if let Some(links) = LINKS.get().cloned() {
        phones::runtime().spawn(async move { links.endpoint_changed().await });
    }
}

/// From here on a device that calls for what an app offers is handed to that app.
pub(crate) fn follow(directory: &Path, apps: crate::java::ConnectionsService) {
    match shared_owner(directory) {
        Ok(owner) => owner
            .permissions()
            .hand_apps_with(move |app, service, stream| {
                let Some(app) = app.app_id() else {
                    return false;
                };
                apps.hand(&app, &service.to_string(), stream.into_raw_fd())
            }),
        Err(error) => log::error!("connections: {error}"),
    }
}

/// Whether paired devices can reach this phone now.
pub(crate) fn reachable(directory: &Path) -> bool {
    shared_owner(directory).is_ok_and(|owner| owner.is_running())
}

/// The devices that may reach what the app offers, as [`of`] gives those it may open.
pub(crate) fn let_in_by(directory: &Path, app: &Principal) -> Result<String, Sentence> {
    Ok(rows(&links(directory)?.let_in_by(app)))
}

/// The devices the person may let to what the app offers, as [`choices`]; an error too when another program has the name.
pub(crate) fn callers(
    directory: &Path,
    app: &Principal,
    service: &str,
) -> Result<String, Sentence> {
    let service: ServiceName = service.parse().map_err(Sentence::quoted)?;
    Ok(chosen_from(&links(directory)?.callers(app, &service)?))
}

pub(crate) fn let_in(
    directory: &Path,
    app: Principal,
    device: &str,
    service: &str,
) -> Result<(), Sentence> {
    let service: ServiceName = service.parse().map_err(Sentence::quoted)?;
    links(directory)?.let_in(app, device.parse()?, service)
}

/// What the app may open, as JSON: `[{"device", "name", "service"}]`.
pub(crate) fn of(directory: &Path, app: &Principal) -> Result<String, Sentence> {
    Ok(rows(&links(directory)?.of(app)))
}

fn rows(links: &[(AppLink, String)]) -> String {
    let rows = links.iter().map(|(link, name)| {
        serde_json::json!({
            "device": link.device.to_string(),
            "name": name,
            "service": link.service.to_string(),
        })
    });
    serde_json::Value::from_iter(rows).to_string()
}

/// The devices to choose from, as JSON: `[{"device", "name", "offers"}]`; an error when that is no name of a service.
pub(crate) fn choices(directory: &Path, service: &str) -> Result<String, Sentence> {
    let service: ServiceName = service.parse().map_err(Sentence::quoted)?;
    Ok(chosen_from(&links(directory)?.choices(&service)))
}

fn chosen_from(choices: &[Choice]) -> String {
    let rows = choices.iter().map(|choice| {
        serde_json::json!({
            "device": choice.key.to_string(),
            "name": choice.name,
            "offers": choice.offers,
        })
    });
    serde_json::Value::from_iter(rows).to_string()
}

/// Asks the paired devices whether they offer the service now, and waits for them: `[{"device", "offers"}]` for each that
/// answered.
pub(crate) fn ask_offers(directory: &Path, service: &str) -> Result<String, Sentence> {
    let service: ServiceName = service.parse().map_err(Sentence::quoted)?;
    let answers = phones::runtime().block_on(links(directory)?.ask_offers(&service));
    let rows = answers.iter().map(
        |(device, offers)| serde_json::json!({"device": device.to_string(), "offers": offers}),
    );
    Ok(serde_json::Value::from_iter(rows).to_string())
}

pub(crate) fn allow(
    directory: &Path,
    app: Principal,
    device: &str,
    service: &str,
) -> Result<(), Sentence> {
    let service: ServiceName = service.parse().map_err(Sentence::quoted)?;
    links(directory)?.allow(app, device.parse()?, service)
}

/// Opens the service and carries it over `local` from then on. Waits for the device; the reason when there is no stream.
pub(crate) fn open(
    directory: &Path,
    app: Principal,
    device: &str,
    service: &str,
    local: UnixStream,
) -> Result<(), (i32, String)> {
    let other = |words: Sentence| (OTHER, words.to_string());
    let links = links(directory).map_err(other)?;
    let device: PeerKey = device.parse().map_err(other)?;
    let service: ServiceName = service
        .parse()
        .map_err(|error| other(Sentence::quoted(error)))?;
    local
        .set_nonblocking(true)
        .map_err(|error| other(Sentence::quoted(error)))?;
    let stream = phones::runtime()
        .block_on(links.open(&app, device, service.clone()))
        .ok_or_else(|| {
            let words = sentence!("this app was not given that service of that device");
            (NOT_CHOSEN, words.to_string())
        })?
        .map_err(|Refusal { why, words }| {
            let why = match why {
                Why::Away => AWAY,
                Why::NotAllowed => NOT_OFFERED,
                Why::NotRunning => NOT_RUNNING,
                Why::Other => OTHER,
            };
            (why, words)
        })?;
    phones::runtime().spawn(async move {
        match tokio::net::UnixStream::from_std(local) {
            Ok(local) => links.carry(&app, device, service, local, stream).await,
            Err(error) => log::error!("connections: {error}"),
        }
    });
    Ok(())
}
