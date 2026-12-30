//! The named services of this computer and who may reach them, with the grants: one lock, one signal of a change. A right holds
//! only for a device that is paired, and goes when the pairing does.
use super::{PermissionError, Permissions, State, now};
use crate::store;
use athena_api::ServiceName;
use athena_core::{
    GrantTable, Lifetime, Principal, Service, ServiceError, ServiceTable, services::Right,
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
        change: impl FnOnce(&GrantTable, &mut ServiceTable) -> Result<T, ServiceError>,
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
        let mut next = state.services.clone();
        let result = change(&state.table, &mut next);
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
        self.change_services(|grants, table| {
            if !paired(grants, &principal) {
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
        self.change_services(|grants, table| {
            if !paired(grants, &principal) {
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
        state.services.of(principal, now())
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
        let (service, lifetime) = state.services.allowed(principal, name, now())?;
        Some((service.clone(), lifetime))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_api::Capability;
    use athena_core::{PeerKey, services::Address};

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
}
