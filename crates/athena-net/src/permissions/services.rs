//! The named services of this computer and who may reach them, with the grants: one lock, one signal of a change. A right holds
//! only for a device that is paired, and goes when the pairing does.
use super::{PermissionError, Permissions, State, now};
use crate::store;
use athena_api::ServiceName;
use athena_core::{
    GrantTable, Lifetime, Principal, Service, ServiceError, ServiceTable,
    services::{Address, Right},
};
use std::{io::ErrorKind, path::Path};

/// The name of the file they are kept in, beside the grants.
pub const FILE: &str = "services.json";

/// What is stored beside the grants at `grants`; empty when nothing is.
pub(super) fn read(grants: &Path) -> Result<ServiceTable, PermissionError> {
    match std::fs::read(grants.with_file_name(FILE)) {
        Ok(bytes) => Ok(ServiceTable::from_json(&bytes)?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(ServiceTable::default()),
        Err(e) => Err(e.into()),
    }
}

fn paired(table: &GrantTable, principal: &Principal) -> bool {
    table
        .iter()
        .any(|g| &g.principal == principal && g.lifetime == Lifetime::Always)
}

/// What an app of this phone offers to every paired device under `name`. A program that was registered under it since goes
/// first.
fn everywhere(state: &State, name: &ServiceName) -> Option<Service> {
    let app = &state.app_links.everywhere_of(name)?.app;
    (state.services.free_for(app, name)).ok()?;
    Some(Service {
        name: name.clone(),
        address: Address::App { app: app.clone() },
        told: true,
    })
}

impl Permissions {
    pub(super) fn stored_services(&self) -> Result<Option<ServiceTable>, PermissionError> {
        self.inner.path.as_deref().map(read).transpose()
    }

    /// Writes `next` and takes it. The lock of the grants is held by the caller, who also says that something changed.
    fn take_services(&self, state: &mut State, next: ServiceTable) -> Result<(), PermissionError> {
        if let Some(path) = &self.inner.path {
            store::write(&path.with_file_name(FILE), &next.to_json())?;
        }
        state.services = next;
        Ok(())
    }

    /// Lets go of the rights of whoever is not paired in `grants`.
    pub(super) fn keep_services(
        &self,
        state: &mut State,
        grants: &GrantTable,
    ) -> Result<(), PermissionError> {
        let stored = match self.stored_services()? {
            Some(stored) => stored,
            None => state.services.clone(),
        };
        let mut next = stored.clone();
        next.keep(now(), |principal| paired(grants, principal));
        if next == stored {
            state.services = stored;
            return Ok(());
        }
        self.take_services(state, next)
    }

    fn change_services<T>(
        &self,
        change: impl FnOnce(&State, &mut ServiceTable) -> Result<T, ServiceError>,
    ) -> Result<T, PermissionError> {
        let mut state = self.state();
        let _lock = (self.inner.path.as_ref())
            .map(|path| store::lock(&path.with_extension("lock")))
            .transpose()?;
        // From what is stored, as for the grants: another program may have changed either.
        if let Some(grants) = self.stored()? {
            state.table = grants;
        }
        if let Some(services) = self.stored_services()? {
            state.services = services;
        }
        if let Some(app_links) = self.stored_app_links()? {
            state.app_links = app_links;
        }
        let mut next = state.services.clone();
        let result = change(&state, &mut next);
        if result.is_ok() && next != state.services {
            self.take_services(&mut state, next)?;
        }
        self.bump(&mut state);
        Ok(result?)
    }

    /// Registers `service`, which allows it to nobody (see [`ServiceTable::register`]).
    pub fn register_service(&self, service: Service) -> Result<(), PermissionError> {
        self.change_services(|_, table| table.register(service))
    }

    /// Lets go of a service and of every right to it. `true` if there was one.
    pub fn unregister_service(&self, name: &ServiceName) -> Result<bool, PermissionError> {
        self.change_services(|_, table| Ok(table.unregister(name)))
    }

    /// Lets a paired device reach one service.
    pub fn allow_service(
        &self,
        principal: Principal,
        service: ServiceName,
        lifetime: Lifetime,
    ) -> Result<(), PermissionError> {
        self.change_services(|state, table| {
            if !paired(&state.table, &principal) {
                return Err(ServiceError::NotPaired);
            }
            table.allow(Right {
                principal,
                service,
                lifetime,
                granted_at: now(),
            })
        })
    }

    /// The person let a paired device to what an app of this phone offers under `service`.
    pub fn allow_app_service(
        &self,
        app: Principal,
        principal: Principal,
        service: ServiceName,
    ) -> Result<(), PermissionError> {
        self.change_services(|state, table| {
            let everywhere = state.app_links.everywhere_of(&service);
            if everywhere.is_some_and(|has| has.app != app) {
                return Err(ServiceError::Taken(service));
            }
            if !paired(&state.table, &principal) {
                return Err(ServiceError::NotPaired);
            }
            table.allow_app(
                app,
                Right {
                    principal,
                    service,
                    lifetime: Lifetime::Always,
                    granted_at: now(),
                },
            )
        })
    }

    /// Takes that back, and with it every stream it has open. `true` if there was something to take.
    pub fn deny_service(
        &self,
        principal: &Principal,
        service: &ServiceName,
    ) -> Result<bool, PermissionError> {
        self.change_services(|_, table| Ok(table.deny(principal, service)))
    }

    /// What is registered and who may reach it.
    pub fn services(&self) -> ServiceTable {
        self.state().services.clone()
    }

    /// The services `principal` may reach now, and until when.
    pub fn services_of(&self, principal: &Principal) -> Vec<(ServiceName, Lifetime)> {
        let state = self.state();
        if !paired(&state.table, principal) {
            return Vec::new();
        }
        let mut services = state.services.of(principal, now());
        for one in state.app_links.everywhere() {
            if everywhere(&state, &one.service).is_some() {
                services.retain(|(name, _)| name != &one.service);
                services.push((one.service.clone(), Lifetime::Always));
            }
        }
        services
    }

    /// The service `name`, when `principal` may reach it now, and until when.
    pub fn service_for(
        &self,
        principal: &Principal,
        name: &ServiceName,
    ) -> Option<(Service, Lifetime)> {
        let state = self.state();
        if !paired(&state.table, principal) {
            return None;
        }
        if let Some(service) = everywhere(&state, name) {
            return Some((service, Lifetime::Always));
        }
        let (service, lifetime) = state.services.allowed(principal, name, now())?;
        Some((service.clone(), lifetime))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_api::Capability;
    use athena_core::PeerKey;

    fn service(port: u16) -> Service {
        Service {
            name: "db".parse().unwrap(),
            address: Address::Port { port },
            told: false,
        }
    }

    #[test]
    fn a_right_needs_a_pairing_and_goes_with_it_also_from_another_program() {
        let home = tempfile::tempdir().unwrap();
        let open = || Permissions::open(home.path()).unwrap();
        let host = open();
        let device = Principal::peer(PeerKey::from_bytes([1; 32]));
        let db = service(1).name;
        host.register_service(service(1)).unwrap();
        let allow =
            |on: &Permissions| on.allow_service(device.clone(), db.clone(), Lifetime::Always);
        assert!(matches!(
            allow(&host),
            Err(PermissionError::Services(ServiceError::NotPaired))
        ));
        open().pair(device.clone(), Capability::Shell).unwrap();
        allow(&open()).unwrap();
        host.reload().unwrap();
        assert!(host.service_for(&device, &db).is_some());

        open().revoke_principal(&device).unwrap();
        host.reload().unwrap();
        assert!(host.service_for(&device, &db).is_none());
        // Paired again, it begins without.
        host.pair(device.clone(), Capability::Shell).unwrap();
        assert!(host.service_for(&device, &db).is_none());
        assert_eq!(host.services().services().len(), 1);
    }

    #[test]
    fn stored_services_that_are_not_right_are_refused_and_stay() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(FILE);
        std::fs::write(&file, b"{").unwrap();
        assert!(Permissions::open(home.path()).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{");
    }

    #[test]
    fn an_app_let_to_every_device_is_reached_by_each_that_is_paired_and_by_no_other() {
        let host = Permissions::in_memory();
        let app = |cert| Principal::app(0, "a.b", athena_core::Cert::from_bytes([cert; 32]));
        let files: ServiceName = "files".parse().unwrap();
        let [early, late] = [1, 2].map(|n| Principal::peer(PeerKey::from_bytes([n; 32])));
        host.pair(early.clone(), Capability::Shell).unwrap();
        host.allow_app_everywhere(app(1), files.clone()).unwrap();
        assert!(host.service_for(&early, &files).is_some());
        assert!(host.services_of(&late).is_empty());
        // One that is paired later needs no other word.
        host.pair(late.clone(), Capability::Shell).unwrap();
        assert_eq!(host.services_of(&late).len(), 1);
        // The name is that app's.
        assert!(host.allow_app_everywhere(app(2), files.clone()).is_err());
        let taken = host.allow_app_service(app(2), early.clone(), files.clone());
        assert!(taken.is_err());
        assert!(host.deny_app_everywhere(&app(1), &files).unwrap());
        assert!(host.service_for(&early, &files).is_none());
    }

    #[test]
    fn a_name_is_one_apps_also_when_two_programs_give_it() {
        let app = |cert| Principal::app(0, "a.b", athena_core::Cert::from_bytes([cert; 32]));
        let files: ServiceName = "files".parse().unwrap();
        let device = Principal::peer(PeerKey::from_bytes([1; 32]));
        for everywhere_first in [false, true] {
            let home = tempfile::tempdir().unwrap();
            let one = Permissions::open(home.path()).unwrap();
            one.pair(device.clone(), Capability::Shell).unwrap();
            // Read before the first gives the name, and told nothing since.
            let other = Permissions::open(home.path()).unwrap();
            let (first, second) = match everywhere_first {
                true => (
                    one.allow_app_everywhere(app(1), files.clone()),
                    other.allow_app_service(app(2), device.clone(), files.clone()),
                ),
                false => (
                    one.allow_app_service(app(1), device.clone(), files.clone()),
                    other.allow_app_everywhere(app(2), files.clone()),
                ),
            };
            first.unwrap();
            assert!(second.unwrap_err().to_string().contains("already"));
            other.reload().unwrap();
            let (service, _) = other.service_for(&device, &files).unwrap();
            assert_eq!(service.address, Address::App { app: app(1) });
        }
    }
}
