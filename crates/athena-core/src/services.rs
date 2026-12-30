//! The services a computer's person registered, and which device may reach which.
//!
//! They are apart from the grants, in a file of their own: an older Athena refuses a table of grants with a capability it does
//! not know, and with it every pairing.
use crate::{Lifetime, Principal};
use athena_api::{ServiceName, says, sentence};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MAX_SERVICES: usize = 32;
pub const MAX_RIGHTS: usize = 256;

/// Where the program of a service listens on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Address {
    /// A socket in the file system.
    Socket { path: PathBuf },
    /// A port on loopback.
    Port { port: u16 },
    /// An app of this phone, which is handed each stream while it runs. Kept only while a device may reach it.
    App { app: Principal },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub name: ServiceName,
    pub address: Address,
    /// Whether the program is told which device calls. Not on a port, which does not say who wrote to it; an app always is.
    pub told: bool,
}

/// One device may reach one service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Right {
    pub principal: Principal,
    pub service: ServiceName,
    pub lifetime: Lifetime,
    pub granted_at: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ServiceError {
    Full,
    Invalid(String),
    NotRegistered(ServiceName),
    ToldOnPort,
    NotOneAddress,
    NotPaired,
    /// The name is another program's.
    Taken(ServiceName),
}
says!(ServiceError {
    Self::Full => sentence!("there are as many services, or devices allowed to them, as are kept; remove one first"),
    Self::Invalid(reason) => sentence!("the stored services are not valid: {reason}", reason = reason),
    Self::NotRegistered(name) => sentence!("no service is called {name} here", name = name.to_string()),
    Self::ToldOnPort => sentence!("a program can be told which device calls only on a socket, not on a port"),
    Self::NotOneAddress => sentence!("a service is at a whole path, from /, or at a port from 1"),
    Self::NotPaired => sentence!("a service is allowed to a device that is paired with this computer"),
    Self::Taken(name) => sentence!("another program here is called {name} already", name = name.to_string()),
});

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceTable {
    services: Vec<Service>,
    rights: Vec<Right>,
}

fn checked(service: &Service) -> Result<(), ServiceError> {
    match &service.address {
        Address::Port { .. } if service.told => Err(ServiceError::ToldOnPort),
        Address::Port { port: 0 } => Err(ServiceError::NotOneAddress),
        Address::Socket { path } if !path.is_absolute() => Err(ServiceError::NotOneAddress),
        Address::App { app } if !service.told || !matches!(app, Principal::App { .. }) => {
            Err(ServiceError::Invalid("not an app".to_owned()))
        }
        _ => Ok(()),
    }
}

impl ServiceTable {
    /// The table in `json`, refused rather than mended when a part of it is not right.
    pub fn from_json(json: &[u8]) -> Result<Self, ServiceError> {
        let invalid = |reason: &str| ServiceError::Invalid(reason.to_owned());
        let table: Self =
            serde_json::from_slice(json).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        if table.services.len() > MAX_SERVICES || table.rights.len() > MAX_RIGHTS {
            return Err(invalid("too many"));
        }
        for (i, service) in table.services.iter().enumerate() {
            checked(service)?;
            if table.services[..i].iter().any(|s| s.name == service.name) {
                return Err(invalid("a service is listed twice"));
            }
        }
        for (i, right) in table.rights.iter().enumerate() {
            let same = |r: &Right| r.principal == right.principal && r.service == right.service;
            if table.rights[..i].iter().any(same) {
                return Err(invalid("a right is listed twice"));
            }
            if table.service(&right.service).is_none() {
                return Err(invalid("a right is for no service"));
            }
        }
        Ok(table)
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).expect("a table of services always serializes")
    }

    pub fn services(&self) -> &[Service] {
        &self.services
    }

    pub fn rights(&self) -> &[Right] {
        &self.rights
    }

    pub fn service(&self, name: &ServiceName) -> Option<&Service> {
        self.services.iter().find(|s| &s.name == name)
    }

    /// Registers `service`, which allows it to nobody. One of that name that was something else goes, with its rights: they
    /// were given for what it was.
    pub fn register(&mut self, service: Service) -> Result<(), ServiceError> {
        checked(&service)?;
        if self.service(&service.name) == Some(&service) {
            return Ok(());
        }
        self.unregister(&service.name);
        if self.services.len() >= MAX_SERVICES {
            return Err(ServiceError::Full);
        }
        self.services.push(service);
        Ok(())
    }

    /// Lets go of a service and of every right to it. `true` if there was one.
    pub fn unregister(&mut self, name: &ServiceName) -> bool {
        let before = self.services.len();
        self.services.retain(|s| &s.name != name);
        self.rights.retain(|r| &r.service != name);
        self.services.len() != before
    }

    /// The service `name` of `app`, or a name it could have. One that is another program's stays that program's.
    pub fn free_for(&self, app: &Principal, name: &ServiceName) -> Result<(), ServiceError> {
        match self.service(name).map(|s| &s.address) {
            None => Ok(()),
            Some(Address::App { app: owner }) if owner == app => Ok(()),
            Some(_) => Err(ServiceError::Taken(name.clone())),
        }
    }

    /// Registers what `app` offers and lets one device to it, together: an app takes no name before a person says yes.
    pub fn allow_app(&mut self, app: Principal, right: Right) -> Result<(), ServiceError> {
        self.free_for(&app, &right.service)?;
        self.register(Service {
            name: right.service.clone(),
            address: Address::App { app },
            told: true,
        })?;
        self.allow(right)
    }

    pub fn allow(&mut self, right: Right) -> Result<(), ServiceError> {
        if self.service(&right.service).is_none() {
            return Err(ServiceError::NotRegistered(right.service));
        }
        self.rights
            .retain(|r| !(r.principal == right.principal && r.service == right.service));
        if self.rights.len() >= MAX_RIGHTS {
            return Err(ServiceError::Full);
        }
        self.rights.push(right);
        Ok(())
    }

    /// Takes one right back. `true` if there was one.
    pub fn deny(&mut self, principal: &Principal, name: &ServiceName) -> bool {
        let before = self.rights.len();
        self.rights
            .retain(|r| !(&r.principal == principal && &r.service == name));
        self.drop_unused_apps();
        self.rights.len() != before
    }

    /// The name an app took is free again with its last right: there is no other way to take it back.
    fn drop_unused_apps(&mut self) {
        let rights = &self.rights;
        self.services.retain(|s| {
            !matches!(s.address, Address::App { .. }) || rights.iter().any(|r| r.service == s.name)
        });
    }

    /// Keeps the rights of the devices for which `stays` holds, and none that ended by `now`.
    pub fn keep(&mut self, now: u64, stays: impl Fn(&Principal) -> bool) {
        self.rights
            .retain(|r| r.lifetime.holds_at(now) && stays(&r.principal));
        self.drop_unused_apps();
    }

    /// The service `name`, when `principal` may reach it at `now`, and until when.
    pub fn allowed(
        &self,
        principal: &Principal,
        name: &ServiceName,
        now: u64,
    ) -> Option<(&Service, Lifetime)> {
        let right = self
            .rights
            .iter()
            .find(|r| &r.principal == principal && &r.service == name)
            .filter(|r| r.lifetime.holds_at(now))?;
        Some((self.service(name)?, right.lifetime))
    }

    /// Every service `principal` may reach at `now`, and until when.
    pub fn of(&self, principal: &Principal, now: u64) -> Vec<(ServiceName, Lifetime)> {
        self.rights
            .iter()
            .filter(|r| &r.principal == principal && r.lifetime.holds_at(now))
            .map(|r| (r.service.clone(), r.lifetime))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PeerKey;

    fn peer(n: u8) -> Principal {
        Principal::peer(PeerKey::from_bytes([n; 32]))
    }
    fn name(text: &str) -> ServiceName {
        text.parse().unwrap()
    }
    fn port(called: &str, port: u16) -> Service {
        Service {
            name: name(called),
            address: Address::Port { port },
            told: false,
        }
    }
    fn right(n: u8, service: &str, lifetime: Lifetime) -> Right {
        Right {
            principal: peer(n),
            service: name(service),
            lifetime,
            granted_at: 0,
        }
    }

    #[test]
    fn a_right_is_for_one_device_one_service_and_its_time() {
        let mut table = ServiceTable::default();
        table.register(port("db", 5432)).unwrap();
        table.register(port("web", 80)).unwrap();
        assert!(
            table.allowed(&peer(1), &name("db"), 0).is_none(),
            "registering allows nothing"
        );
        table
            .allow(right(1, "db", Lifetime::Until { unix: 10 }))
            .unwrap();
        assert!(table.allowed(&peer(1), &name("db"), 9).is_some());
        assert!(table.allowed(&peer(1), &name("db"), 10).is_none());
        assert!(table.allowed(&peer(1), &name("web"), 9).is_none());
        assert!(table.allowed(&peer(2), &name("db"), 9).is_none());
        assert_eq!(
            table.allow(right(1, "none", Lifetime::Always)),
            Err(ServiceError::NotRegistered(name("none")))
        );
    }

    #[test]
    fn a_name_given_to_something_else_takes_no_right_with_it() {
        let mut table = ServiceTable::default();
        table.register(port("db", 5432)).unwrap();
        table.allow(right(1, "db", Lifetime::Always)).unwrap();
        table.register(port("db", 5432)).unwrap();
        assert!(table.allowed(&peer(1), &name("db"), 0).is_some());
        table.register(port("db", 22)).unwrap();
        assert!(table.allowed(&peer(1), &name("db"), 0).is_none());
    }

    #[test]
    fn who_calls_is_told_on_a_socket_only() {
        let mut table = ServiceTable::default();
        let told = Service {
            told: true,
            ..port("db", 5432)
        };
        assert_eq!(table.register(told.clone()), Err(ServiceError::ToldOnPort));
        let stored = serde_json::json!({ "services": [told], "rights": [] });
        assert_eq!(
            ServiceTable::from_json(stored.to_string().as_bytes()),
            Err(ServiceError::ToldOnPort)
        );
        let relative = Service {
            address: Address::Socket {
                path: "a.sock".into(),
            },
            ..told
        };
        assert_eq!(table.register(relative), Err(ServiceError::NotOneAddress));
    }

    #[test]
    fn what_is_stored_is_read_back_and_what_is_not_right_is_refused() {
        let mut table = ServiceTable::default();
        table.register(port("db", 5432)).unwrap();
        table.allow(right(1, "db", Lifetime::Always)).unwrap();
        assert_eq!(ServiceTable::from_json(&table.to_json()), Ok(table.clone()));
        let mut twice = table.clone();
        twice.rights.push(twice.rights[0].clone());
        let mut loose = table;
        loose.services.clear();
        for wrong in [twice.to_json(), loose.to_json(), b"{}x".to_vec()] {
            assert!(ServiceTable::from_json(&wrong).is_err());
        }
    }

    #[test]
    fn an_app_takes_a_name_with_its_first_right_and_frees_it_with_the_last() {
        let app = |cert| Principal::app(0, "a.b", crate::Cert::from_bytes([cert; 32]));
        let name: ServiceName = "files".parse().unwrap();
        let right = |n| Right {
            principal: peer(n),
            service: name.clone(),
            lifetime: Lifetime::Always,
            granted_at: 0,
        };
        let mut table = ServiceTable::default();
        table.allow_app(app(1), right(1)).unwrap();
        table.allow_app(app(1), right(2)).unwrap();
        // Again for the same device, and the same package signed by someone else.
        table.allow_app(app(1), right(2)).unwrap();
        let taken = Err(ServiceError::Taken(name.clone()));
        assert_eq!(table.allow_app(app(2), right(3)), taken);
        assert_eq!(ServiceTable::from_json(&table.to_json()).unwrap(), table);
        table.deny(&peer(1), &name);
        assert!(table.service(&name).is_some());
        table.keep(0, |principal| principal != &peer(2));
        assert_eq!(table, ServiceTable::default());

        let socket = Service {
            name: name.clone(),
            address: Address::Socket {
                path: "/run/files".into(),
            },
            told: true,
        };
        table.register(socket).unwrap();
        assert_eq!(table.allow_app(app(1), right(1)), taken);
        table.deny(&peer(1), &name);
        assert!(table.service(&name).is_some());
    }
}
