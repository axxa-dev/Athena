//! Named services of paired devices for the apps of this phone (`docs/building-on-athena.md`). An app has one only after the
//! person chose the device for it; the device then decides, as for any caller, whether this phone may reach the service.
use crate::{
    network::Choices,
    owner::Owner,
    phones::{Phone, Phones},
    service_link::{self, Links, Refusal, Stream, Wanted},
};
use athena_api::{Sentence, ServiceName};
use athena_core::{AppLink, Lifetime, PeerKey, Principal, services::Address};
use athena_net::{
    Endpoint, bind,
    control::{self, ControlError},
    identity,
    permissions::Permissions,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::net::UnixStream;

/// How long a device may take to say what it offers, while the person looks at the choice.
const ASKING: Duration = Duration::from_secs(10);

/// Gives an endpoint with this device's key that another part of this process has open.
type Elsewhere = Box<dyn Fn() -> Option<Endpoint> + Send + Sync>;

pub struct AppLinks {
    owner: Arc<Owner>,
    links: Links,
    elsewhere: Elsewhere,
    /// Opened for apps alone, when nothing else has one.
    own: tokio::sync::Mutex<Option<Endpoint>>,
    /// The same, to be lent without waiting.
    lent: Mutex<Option<Endpoint>>,
}

/// A device the person may choose for an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub key: PeerKey,
    pub name: String,
    /// It said that it offers the service to this phone when it last answered.
    pub offers: bool,
}

impl AppLinks {
    /// `elsewhere` is asked after the host: two endpoints with one key would push each other out at the relay.
    pub fn new(
        owner: Arc<Owner>,
        elsewhere: impl Fn() -> Option<Endpoint> + Send + Sync + 'static,
    ) -> Self {
        Self {
            owner,
            links: Links::default(),
            elsewhere: Box::new(elsewhere),
            own: tokio::sync::Mutex::new(None),
            lent: Mutex::new(None),
        }
    }

    /// The paired devices, those that offer `service` first.
    pub fn choices(&self, service: &ServiceName) -> Vec<Choice> {
        choices(Phones::new(self.owner.home()).list(), service)
    }

    /// Asks every paired device what it offers now: a right given since the last connection is not known here. Those that
    /// answered in time, and whether each offers `service`.
    pub async fn ask_offers(&self, service: &ServiceName) -> Vec<(PeerKey, bool)> {
        let Ok(endpoint) = self.endpoint().await else {
            return Vec::new();
        };
        let phones = Phones::new(self.owner.home());
        let card = self.owner.permissions().own_card();
        let mut asked = tokio::task::JoinSet::new();
        for phone in phones.list().into_iter().filter(|phone| phone.paired) {
            let Ok((_, address)) = crate::parse_connect_code(&phone.code) else {
                continue;
            };
            let (endpoint, card, phones) = (
                endpoint.clone(),
                card.clone(),
                Phones::new(self.owner.home()),
            );
            let offered = service.offered();
            asked.spawn(async move {
                let hello = control::hello(&endpoint, address, card);
                let offers = match tokio::time::timeout(ASKING, hello).await {
                    Ok(Ok(welcome)) => welcome.offered,
                    // It answered, and lets this phone do nothing.
                    Ok(Err(ControlError::Refused)) => Vec::new(),
                    _ => return None,
                };
                let _ = phones.offered(&phone.key, &offers);
                Some((phone.key.parse().ok()?, offers.contains(&offered)))
            });
        }
        let mut answers = Vec::new();
        while let Some(answer) = asked.join_next().await {
            answers.extend(answer.ok().flatten());
        }
        answers
    }

    /// What `app` may open, with the name each device has here. Nothing else of the devices is told to an app.
    pub fn of(&self, app: &Principal) -> Vec<(AppLink, String)> {
        named(self.owner.permissions(), &Phones::new(self.owner.home()))
            .into_iter()
            .filter(|(link, _)| &link.app == app)
            .collect()
    }

    /// The person chose `device` for `app`.
    pub fn allow(
        &self,
        app: Principal,
        device: PeerKey,
        service: ServiceName,
    ) -> Result<(), Sentence> {
        // Only a device that is kept: the choice may have been open while it was forgotten.
        Phones::new(self.owner.home()).get(&device.to_string())?;
        self.owner
            .permissions()
            .allow_app_link(app, device, service)
            .map_err(Sentence::quoted)
    }

    /// The devices the person may let to what `app` offers under `service`; an error when another program has that name.
    pub fn callers(&self, app: &Principal, service: &ServiceName) -> Result<Vec<Choice>, Sentence> {
        let permissions = self.owner.permissions();
        (permissions.services().free_for(app, service)).map_err(Sentence::quoted)?;
        let phones = Phones::new(self.owner.home()).list();
        let paired = permissions.list().into_iter().filter_map(|grant| {
            let Principal::Peer { key } = &grant.principal else {
                return None;
            };
            (grant.lifetime == Lifetime::Always).then(|| Choice {
                key: *key,
                name: called(permissions, &phones, key),
                offers: true,
            })
        });
        let mut paired: Vec<_> = paired.collect();
        paired.sort_by_key(|choice| (choice.name.to_lowercase(), choice.key.to_string()));
        paired.dedup_by_key(|choice| choice.key);
        Ok(paired)
    }

    /// The person let `device` to what `app` offers.
    pub fn let_in(
        &self,
        app: Principal,
        device: PeerKey,
        service: ServiceName,
    ) -> Result<(), Sentence> {
        self.owner
            .permissions()
            .allow_app_service(app, Principal::peer(device), service)
            .map_err(Sentence::quoted)
    }

    /// The devices that may reach what `app` offers, with the name each has here.
    pub fn let_in_by(&self, app: &Principal) -> Vec<(AppLink, String)> {
        inward(self.owner.permissions(), &Phones::new(self.owner.home()))
            .into_iter()
            .filter(|(link, _)| &link.app == app)
            .collect()
    }

    /// Opens the service for `app`; `None` when the person has not allowed it that.
    pub async fn open(
        &self,
        app: &Principal,
        device: PeerKey,
        service: ServiceName,
    ) -> Option<Result<Stream, Refusal>> {
        let permissions = self.owner.permissions();
        if !permissions.app_may_open(app, &device, &service) {
            return None;
        }
        let wanted = Wanted {
            device: device.to_string(),
            service,
        };
        let opened = async {
            let endpoint = self.endpoint().await?;
            self.links.open(self.owner.home(), &endpoint, &wanted).await
        }
        .await;
        Some(opened)
    }

    /// Carries what [`open`](Self::open) gave until either side is done or the person takes the right back.
    pub async fn carry(
        &self,
        app: &Principal,
        device: PeerKey,
        service: ServiceName,
        mut local: UnixStream,
        mut stream: Stream,
    ) {
        let permissions = self.owner.permissions();
        tokio::select! {
            // A right that ended is seen before anything else is carried.
            biased;
            () = taken_back(permissions, app, &device, &service) => {}
            () = service_link::carry(&mut local, &mut stream) => {}
        }
    }

    /// The endpoint opened for apps alone, while there is one.
    pub fn endpoint_now(&self) -> Option<Endpoint> {
        let lent = self.lent.lock().unwrap_or_else(|e| e.into_inner());
        lent.clone().filter(|e| !e.is_closed())
    }

    async fn endpoint(&self) -> Result<Endpoint, Sentence> {
        if let Some(endpoint) = self.owner.endpoint().or_else(|| (self.elsewhere)())
            && !endpoint.is_closed()
        {
            return Ok(endpoint);
        }
        let mut own = self.own.lock().await;
        if let Some(endpoint) = own.as_ref().filter(|e| !e.is_closed()) {
            return Ok(endpoint.clone());
        }
        let network = Choices::read(self.owner.settings())?.network()?;
        let key = identity::load(self.owner.home()).map_err(Sentence::quoted)?;
        let endpoint = bind(key, network).await.map_err(Sentence::quoted)?;
        *self.lent.lock().unwrap_or_else(|e| e.into_inner()) = Some(endpoint.clone());
        *own = Some(endpoint.clone());
        Ok(endpoint)
    }

    /// The host started or stopped, or the key or the network is another: what goes out from the old endpoint ends.
    pub async fn endpoint_changed(&self) {
        let own = self.own.lock().await.take();
        self.lent.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(endpoint) = own {
            endpoint.close().await;
        }
    }
}

/// Every right of an app here, with the name its device has; one of a device kept no more is left out.
pub fn named(permissions: &Permissions, phones: &Phones) -> Vec<(AppLink, String)> {
    let kept = phones.list();
    permissions
        .app_links()
        .into_iter()
        .filter_map(|link| {
            let key = link.device.to_string();
            let phone = kept.iter().find(|phone| phone.key == key)?;
            Some((link, phone.name.clone()))
        })
        .collect()
}

/// Every device that may reach what an app of this phone offers, as [`named`] gives the other direction.
pub fn inward(permissions: &Permissions, phones: &Phones) -> Vec<(AppLink, String)> {
    let (table, kept) = (permissions.services(), phones.list());
    let rows = table.rights().iter().filter_map(|right| {
        let Address::App { app } = &table.service(&right.service)?.address else {
            return None;
        };
        let Principal::Peer { key } = &right.principal else {
            return None;
        };
        let link = AppLink {
            app: app.clone(),
            device: *key,
            service: right.service.clone(),
            granted_at: right.granted_at,
        };
        Some((link, called(permissions, &kept, key)))
    });
    rows.collect()
}

/// The name the person gave the device, else the one it says it has, else the start of its key.
fn called(permissions: &Permissions, phones: &[Phone], key: &PeerKey) -> String {
    let text = key.to_string();
    let kept = phones.iter().find(|phone| phone.key == text);
    kept.map(|phone| phone.name.clone())
        .or_else(|| Some(permissions.card(&Principal::peer(*key))?.name))
        .unwrap_or_else(|| text[..8].to_owned())
}

fn choices(phones: Vec<Phone>, service: &ServiceName) -> Vec<Choice> {
    let offered = service.offered();
    let mut choices: Vec<_> = phones
        .into_iter()
        .filter(|phone| phone.paired)
        .filter_map(|phone| {
            Some(Choice {
                key: phone.key.parse().ok()?,
                offers: phone.offers.contains(&offered),
                name: phone.name,
            })
        })
        .collect();
    choices.sort_by_key(|choice| !choice.offers);
    choices
}

async fn taken_back(
    permissions: &Permissions,
    app: &Principal,
    device: &PeerKey,
    service: &ServiceName,
) {
    let mut changed = permissions.subscribe();
    while permissions.app_may_open(app, device, service) {
        if changed.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_core::Cert;

    fn kept(home: &std::path::Path, n: u8, name: &str) -> PeerKey {
        let key = athena_net::SecretKey::from_bytes(&[n; 32]).public();
        let phones = Phones::new(home);
        let key = phones.add_found(&key.to_string(), name).unwrap();
        key.parse().unwrap()
    }

    #[test]
    fn a_person_chooses_among_paired_devices_those_that_offer_it_first() {
        let home = tempfile::tempdir().unwrap();
        let (a, b) = (kept(home.path(), 1, "A"), kept(home.path(), 2, "B"));
        kept(home.path(), 3, "not paired");
        let notes: ServiceName = "notes".parse().unwrap();
        let phones = Phones::new(home.path());
        for key in [a, b] {
            phones.set_paired(&key.to_string(), true).unwrap();
        }
        phones.offered(&b.to_string(), &[notes.offered()]).unwrap();
        let shown = choices(phones.list(), &notes);
        let shown: Vec<_> = shown.iter().map(|c| (c.key, c.offers)).collect();
        assert_eq!(shown, [(b, true), (a, false)]);
    }

    #[test]
    fn an_app_is_reached_by_the_device_the_person_let_to_it() {
        let home = tempfile::tempdir().unwrap();
        let owner = Arc::new(Owner::open(home.path()).unwrap());
        let device = kept(home.path(), 1, "Desk");
        let principal = Principal::peer(device);
        let links = AppLinks::new(owner.clone(), || None);
        let app = |cert| Principal::app(0, "a.b", Cert::from_bytes([cert; 32]));
        let files: ServiceName = "files".parse().unwrap();
        // Known, and not let in: it is no choice.
        assert!(links.callers(&app(1), &files).unwrap().is_empty());
        assert!(links.let_in(app(1), device, files.clone()).is_err());
        (owner.permissions())
            .pair(principal, athena_api::Capability::AdbTunnel)
            .unwrap();
        assert_eq!(links.callers(&app(1), &files).unwrap()[0].name, "Desk");
        links.let_in(app(1), device, files.clone()).unwrap();
        assert_eq!(links.let_in_by(&app(1))[0].1, "Desk");
        assert!(links.let_in_by(&app(2)).is_empty());
        assert!(links.callers(&app(2), &files).is_err());
    }

    #[tokio::test]
    async fn an_app_opens_and_learns_nothing_that_was_not_chosen_for_it() {
        let home = tempfile::tempdir().unwrap();
        let device = kept(home.path(), 1, "A");
        let owner = Arc::new(Owner::open(home.path()).unwrap());
        let links = AppLinks::new(owner, || None);
        let app = |cert| Principal::app(0, "a.b", Cert::from_bytes([cert; 32]));
        let notes: ServiceName = "notes".parse().unwrap();
        links.allow(app(1), device, notes.clone()).unwrap();
        assert_eq!(links.of(&app(1)).len(), 1);
        // The same package signed by someone else.
        assert!(links.of(&app(2)).is_empty());
        assert!(links.open(&app(2), device, notes.clone()).await.is_none());
        let other = "other".parse().unwrap();
        assert!(links.open(&app(1), device, other).await.is_none());
        let stranger = PeerKey::from_bytes([9; 32]);
        assert!(links.allow(app(1), stranger, notes).is_err());
    }
}
