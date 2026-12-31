//! What the apps of this phone may open on other devices, with the grants: one lock, one signal of a change.
use super::{PermissionError, Permissions, now};
use crate::store;
use athena_api::ServiceName;
use athena_core::{
    AppEverywhere, AppLink, AppLinkError, AppLinkTable, PeerKey, Principal, ServiceTable,
};
use std::{io::ErrorKind, path::Path};

/// The name of the file they are kept in, beside the grants.
pub const FILE: &str = "app-links.json";

/// What is stored beside the grants at `grants`; empty when nothing is.
pub(super) fn read(grants: &Path) -> Result<AppLinkTable, PermissionError> {
    match std::fs::read(grants.with_file_name(FILE)) {
        Ok(bytes) => Ok(AppLinkTable::from_json(&bytes)?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(AppLinkTable::default()),
        Err(e) => Err(e.into()),
    }
}

impl Permissions {
    pub(super) fn stored_app_links(&self) -> Result<Option<AppLinkTable>, PermissionError> {
        self.inner.path.as_deref().map(read).transpose()
    }

    fn change_app_links<T>(
        &self,
        change: impl FnOnce(&ServiceTable, &mut AppLinkTable) -> Result<T, AppLinkError>,
    ) -> Result<T, PermissionError> {
        let mut state = self.state();
        let _lock = (self.inner.path.as_ref())
            .map(|path| store::lock(&path.with_extension("lock")))
            .transpose()?;
        // From what is stored, as for the grants.
        if let Some(stored) = self.stored_app_links()? {
            state.app_links = stored;
        }
        if let Some(stored) = self.stored_services()? {
            state.services = stored;
        }
        let mut next = state.app_links.clone();
        let result = change(&state.services, &mut next)?;
        if next != state.app_links {
            if let Some(path) = &self.inner.path {
                store::write(&path.with_file_name(FILE), &next.to_json())?;
            }
            state.app_links = next;
            self.bump(&mut state);
        }
        Ok(result)
    }

    /// Lets an app of this phone open one service of one device, until it is taken back.
    pub fn allow_app_link(
        &self,
        app: Principal,
        device: PeerKey,
        service: ServiceName,
    ) -> Result<(), PermissionError> {
        self.change_app_links(|_, table| {
            table.allow(AppLink {
                app,
                device,
                service,
                granted_at: now(),
            })
        })
    }

    /// Takes that back, and with it every stream the app has open there. `true` if there was something to take.
    pub fn deny_app_link(
        &self,
        app: &Principal,
        device: &PeerKey,
        service: &ServiceName,
    ) -> Result<bool, PermissionError> {
        self.change_app_links(|_, table| Ok(table.deny(app, device, service)))
    }

    /// Lets go of what every app was allowed on a device that is kept no more. Said also when nothing was: an app that has
    /// every device has that one no more.
    pub fn forget_app_links(&self, device: &PeerKey) -> Result<(), PermissionError> {
        self.change_app_links(|_, table| {
            table.forget_device(device);
            Ok(())
        })?;
        self.touch();
        Ok(())
    }

    /// Lets an app of this phone and every paired device reach each other under `service` (see [`AppEverywhere`]).
    pub fn allow_app_everywhere(
        &self,
        app: Principal,
        service: ServiceName,
    ) -> Result<(), PermissionError> {
        // Under the lock of both: another program may have given the name since this one last read.
        self.change_app_links(|services, table| {
            if services.free_for(&app, &service).is_err() {
                return Err(AppLinkError::Taken(service));
            }
            table.allow_everywhere(AppEverywhere {
                app,
                service,
                granted_at: now(),
            })
        })
    }

    /// Takes that back, and with it every stream it has open. What was allowed for one device stays.
    pub fn deny_app_everywhere(
        &self,
        app: &Principal,
        service: &ServiceName,
    ) -> Result<bool, PermissionError> {
        self.change_app_links(|_, table| Ok(table.deny_everywhere(app, service)))
    }

    pub fn apps_everywhere(&self) -> Vec<AppEverywhere> {
        self.state().app_links.everywhere().to_vec()
    }

    /// The app that has `service` with every paired device.
    pub fn app_everywhere(&self, service: &ServiceName) -> Option<Principal> {
        let state = self.state();
        Some(state.app_links.everywhere_of(service)?.app.clone())
    }

    pub fn app_links(&self) -> Vec<AppLink> {
        self.state().app_links.links().to_vec()
    }

    /// Whether `device` was allowed the app by itself; see [`Self::app_everywhere`] for the other way.
    pub fn app_may_open(&self, app: &Principal, device: &PeerKey, service: &ServiceName) -> bool {
        self.state().app_links.allowed(app, device, service)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_core::Cert;

    #[test]
    fn what_an_app_may_open_is_kept_and_goes_with_the_device() {
        let home = tempfile::tempdir().unwrap();
        let app = Principal::app(0, "a.b", Cert::from_bytes([1; 32]));
        let device = PeerKey::from_bytes([2; 32]);
        let name: ServiceName = "db".parse().unwrap();
        let here = Permissions::open(home.path()).unwrap();
        here.allow_app_link(app.clone(), device, name.clone())
            .unwrap();
        let again = Permissions::open(home.path()).unwrap();
        assert!(again.app_may_open(&app, &device, &name));
        again.forget_app_links(&device).unwrap();
        here.reload().unwrap();
        assert!(!here.app_may_open(&app, &device, &name));
    }

    #[test]
    fn stored_links_that_are_not_right_are_refused_and_stay() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(FILE);
        std::fs::write(&file, b"{").unwrap();
        assert!(Permissions::open(home.path()).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{");
    }
}
