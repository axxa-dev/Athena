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
        let (permissions, phones) = (self.owner.permissions(), Phones::new(self.owner.home()));
        let mut rows = named(permissions, &phones);
        rows.retain(|(link, _)| &link.app == app);
        // With every device: those that offer it now.
        for one in permissions
            .apps_everywhere()
            .iter()
            .filter(|e| &e.app == app)
        {
            for choice in choices(phones.list(), &one.service) {
                let same = |(link, _): &(AppLink, String)| {
                    link.device == choice.key && link.service == one.service
                };
                if choice.offers && !rows.iter().any(same) {
                    let link = AppLink {
                        app: app.clone(),
                        device: choice.key,
                        service: one.service.clone(),
                        granted_at: one.granted_at,
                    };
                    rows.push((link, choice.name));
                }
            }
        }
        rows
    }

    /// Whether the person may give `app` every device for `service`: no other program here has that name.
    pub fn may_be_everywhere(&self, app: &Principal, service: &ServiceName) -> bool {
        let permissions = self.owner.permissions();
        permissions.services().free_for(app, service).is_ok()
            && (permissions.app_everywhere(service)).is_none_or(|has| &has == app)
    }

    /// The person gave `app` every paired device for `service`, in both directions.
    pub fn allow_everywhere(&self, app: Principal, service: ServiceName) -> Result<(), Sentence> {
        (self.owner.permissions())
            .allow_app_everywhere(app, service)
            .map_err(Sentence::quoted)
    }

    pub fn is_everywhere(&self, app: &Principal, service: &ServiceName) -> bool {
        self.owner.permissions().app_everywhere(service).as_ref() == Some(app)
    }

    /// Whether any device is paired so that it could be let to what an app offers.
    pub fn any_caller(&self) -> bool {
        !paired_here(self.owner.permissions()).is_empty()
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
        if !self.may_be_everywhere(app, service) {
            let taken = athena_core::ServiceError::Taken(service.clone());
            return Err(Sentence::quoted(taken));
        }
        let phones = Phones::new(self.owner.home()).list();
        let paired = paired_here(permissions).into_iter().map(|key| Choice {
            name: called(permissions, &phones, &key),
            key,
            offers: true,
        });
        let mut paired: Vec<_> = paired.collect();
        paired.sort_by_key(|choice| (choice.name.to_lowercase(), choice.key.to_string()));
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
        let (permissions, phones) = (self.owner.permissions(), Phones::new(self.owner.home()));
        let mut rows = inward(permissions, &phones);
        rows.retain(|(link, _)| &link.app == app);
        for one in permissions
            .apps_everywhere()
            .iter()
            .filter(|e| &e.app == app)
        {
            rows.retain(|(link, _)| link.service != one.service);
            let kept = phones.list();
            rows.extend(paired_here(permissions).into_iter().map(|device| {
                let link = AppLink {
                    app: app.clone(),
                    device,
                    service: one.service.clone(),
                    granted_at: one.granted_at,
                };
                (link, called(permissions, &kept, &device))
            }));
        }
        rows
    }

    /// Opens the service for `app`; `None` when the person has not allowed it that.
    pub async fn open(
        &self,
        app: &Principal,
        device: PeerKey,
        service: ServiceName,
    ) -> Option<Result<Stream, Refusal>> {
        if !self.may_open(app, &device, &service) {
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

    /// The person allowed `app` this device, or every one and this is paired.
    fn may_open(&self, app: &Principal, device: &PeerKey, service: &ServiceName) -> bool {
        if (self.owner.permissions()).app_may_open(app, device, service) {
            return true;
        }
        let paired = || Phones::new(self.owner.home()).get(&device.to_string());
        self.is_everywhere(app, service) && paired().is_ok_and(|phone| phone.paired)
    }

    async fn taken_back(&self, app: &Principal, device: &PeerKey, service: &ServiceName) {
        let mut changed = self.owner.permissions().subscribe();
        while self.may_open(app, device, service) {
            if changed.changed().await.is_err() {
                return;
            }
        }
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
        tokio::select! {
            // A right that ended is seen before anything else is carried.
            biased;
            () = self.taken_back(app, &device, &service) => {}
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

/// The devices that are paired so that they may reach this one, each once.
fn paired_here(permissions: &Permissions) -> Vec<PeerKey> {
    let mut keys = Vec::new();
    for grant in permissions.list() {
        if let (Principal::Peer { key }, Lifetime::Always) = (&grant.principal, grant.lifetime)
            && !keys.contains(key)
        {
            keys.push(*key);
        }
    }
    keys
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
    async fn one_word_gives_an_app_every_paired_device_that_offers_it_and_no_other() {
        let home = tempfile::tempdir().unwrap();
        let owner = Arc::new(Owner::open(home.path()).unwrap());
        let links = AppLinks::new(owner.clone(), || None);
        let app = |cert| Principal::app(0, "a.b", Cert::from_bytes([cert; 32]));
        let files: ServiceName = "files".parse().unwrap();
        let phones = Phones::new(home.path());
        links.allow_everywhere(app(1), files.clone()).unwrap();
        // Paired after the word was given.
        let (offers, silent) = (kept(home.path(), 1, "A"), kept(home.path(), 2, "B"));
        let stranger = kept(home.path(), 3, "not paired");
        for key in [offers, silent] {
            phones.set_paired(&key.to_string(), true).unwrap();
        }
        (phones.offered(&offers.to_string(), &[files.offered()])).unwrap();
        let shown: Vec<_> = links.of(&app(1)).iter().map(|(l, _)| l.device).collect();
        assert_eq!(shown, [offers]);
        assert!(links.may_open(&app(1), &silent, &files));
        assert!(!links.may_open(&app(1), &stranger, &files));
        assert!(!links.may_open(&app(2), &offers, &files));
        // The other direction, by the pairing of that direction.
        assert!(links.let_in_by(&app(1)).is_empty() && !links.any_caller());
        (owner.permissions())
            .pair(Principal::peer(silent), athena_api::Capability::AdbTunnel)
            .unwrap();
        assert_eq!(links.let_in_by(&app(1))[0].0.device, silent);
        // Unpaired, it is reached no more.
        phones.set_paired(&offers.to_string(), false).unwrap();
        assert!(!links.may_open(&app(1), &offers, &files) && links.of(&app(1)).is_empty());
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
