//! Which app of this phone may open which service of which paired device. The other device decides on its own whether this phone
//! reaches the service at all; this is only about who may use that here.
use crate::{PeerKey, Principal};
use athena_api::{Audience, ServiceName, says, sentence};
use serde::{Deserialize, Serialize};

pub const MAX_APP_LINKS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppLink {
    pub app: Principal,
    pub device: PeerKey,
    pub service: ServiceName,
    pub granted_at: u64,
}

/// One word of the person's for one app and one service: with every paired device, also those paired later, and in both
/// directions. The app may open the service there, and they may open what it offers under that name here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppEverywhere {
    pub app: Principal,
    pub service: ServiceName,
    pub granted_at: u64,
}

impl AppLink {
    fn is(&self, app: &Principal, device: &PeerKey, service: &ServiceName) -> bool {
        &self.app == app && &self.device == device && &self.service == service
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum AppLinkError {
    Full,
    Invalid(String),
    NotAnApp,
    /// The name is another program's.
    Taken(ServiceName),
}
says!(AppLinkError {
    Self::Full => sentence!("as many apps may open services as are kept; take one back first"),
    Self::Invalid(reason) => sentence!("the stored services of apps are not valid: {reason}", reason = reason),
    Self::NotAnApp => sentence!("only an app of this phone can be allowed that"),
    Self::Taken(name) => sentence!("another program here is called {name} already", name = name.to_string()),
});

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppLinkTable {
    links: Vec<AppLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    everywhere: Vec<AppEverywhere>,
}

impl AppLinkTable {
    /// The table in `json`, refused rather than mended when a part of it is not right.
    pub fn from_json(json: &[u8]) -> Result<Self, AppLinkError> {
        let invalid = |reason: &str| AppLinkError::Invalid(reason.to_owned());
        let table: Self =
            serde_json::from_slice(json).map_err(|e| AppLinkError::Invalid(e.to_string()))?;
        if table.links.len() > MAX_APP_LINKS || table.everywhere.len() > MAX_APP_LINKS {
            return Err(invalid("too many"));
        }
        for (i, link) in table.links.iter().enumerate() {
            if link.app.audience() != Audience::App {
                return Err(invalid("one is not for an app"));
            }
            let same = |l: &AppLink| l.is(&link.app, &link.device, &link.service);
            if table.links[..i].iter().any(same) {
                return Err(invalid("one is listed twice"));
            }
        }
        for (i, one) in table.everywhere.iter().enumerate() {
            if one.app.audience() != Audience::App {
                return Err(invalid("one is not for an app"));
            }
            if table.everywhere[..i]
                .iter()
                .any(|e| e.service == one.service)
            {
                return Err(invalid("a service is of two apps"));
            }
        }
        Ok(table)
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).expect("a table of app links always serializes")
    }

    pub fn links(&self) -> &[AppLink] {
        &self.links
    }

    pub fn allow(&mut self, link: AppLink) -> Result<(), AppLinkError> {
        if link.app.audience() != Audience::App {
            return Err(AppLinkError::NotAnApp);
        }
        if self.allowed(&link.app, &link.device, &link.service) {
            return Ok(());
        }
        if self.links.len() >= MAX_APP_LINKS {
            return Err(AppLinkError::Full);
        }
        self.links.push(link);
        Ok(())
    }

    /// Takes one back. `true` if there was one.
    pub fn deny(&mut self, app: &Principal, device: &PeerKey, service: &ServiceName) -> bool {
        let before = self.links.len();
        self.links.retain(|l| !l.is(app, device, service));
        self.links.len() != before
    }

    /// Nothing of a device that is kept no more stays: added again, it begins without.
    pub fn forget_device(&mut self, device: &PeerKey) {
        self.links.retain(|l| &l.device != device);
    }

    pub fn everywhere(&self) -> &[AppEverywhere] {
        &self.everywhere
    }

    /// The app that has `service` with every paired device.
    pub fn everywhere_of(&self, service: &ServiceName) -> Option<&AppEverywhere> {
        self.everywhere.iter().find(|e| &e.service == service)
    }

    /// A name is one app's: the devices that call for it could not say which they mean.
    pub fn allow_everywhere(&mut self, one: AppEverywhere) -> Result<(), AppLinkError> {
        if one.app.audience() != Audience::App {
            return Err(AppLinkError::NotAnApp);
        }
        match self.everywhere_of(&one.service) {
            Some(kept) if kept.app == one.app => return Ok(()),
            Some(_) => return Err(AppLinkError::Taken(one.service)),
            None if self.everywhere.len() >= MAX_APP_LINKS => return Err(AppLinkError::Full),
            None => {}
        }
        self.everywhere.push(one);
        Ok(())
    }

    /// `true` if there was one.
    pub fn deny_everywhere(&mut self, app: &Principal, service: &ServiceName) -> bool {
        let before = self.everywhere.len();
        (self.everywhere).retain(|e| !(&e.app == app && &e.service == service));
        self.everywhere.len() != before
    }

    /// Whether the person allowed the app this one device for the service.
    pub fn allowed(&self, app: &Principal, device: &PeerKey, service: &ServiceName) -> bool {
        self.links.iter().any(|l| l.is(app, device, service))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cert;

    fn app(package: &str, cert: u8) -> Principal {
        Principal::app(0, package, Cert::from_bytes([cert; 32]))
    }
    fn link(app: Principal, device: u8, service: &str) -> AppLink {
        AppLink {
            app,
            device: PeerKey::from_bytes([device; 32]),
            service: service.parse().unwrap(),
            granted_at: 0,
        }
    }
    fn has(table: &AppLinkTable, l: &AppLink) -> bool {
        table.allowed(&l.app, &l.device, &l.service)
    }

    #[test]
    fn a_link_is_for_one_app_one_device_and_one_service() {
        let mut table = AppLinkTable::default();
        let given = link(app("a.b", 1), 1, "db");
        table.allow(given.clone()).unwrap();
        assert!(has(&table, &given));
        for other in [
            link(app("a.b", 2), 1, "db"),
            link(app("a.c", 1), 1, "db"),
            link(app("a.b", 1), 2, "db"),
            link(app("a.b", 1), 1, "web"),
        ] {
            assert!(!has(&table, &other), "{other:?}");
        }
        table.forget_device(&PeerKey::from_bytes([1; 32]));
        assert!(!has(&table, &given));
    }

    #[test]
    fn a_word_for_every_device_is_of_one_app_and_outlives_a_forgotten_device() {
        let one = |app| AppEverywhere {
            app,
            service: "db".parse().unwrap(),
            granted_at: 0,
        };
        let mut table = AppLinkTable::default();
        table.allow_everywhere(one(app("a.b", 1))).unwrap();
        table.allow_everywhere(one(app("a.b", 1))).unwrap();
        let db: ServiceName = "db".parse().unwrap();
        // The same package signed by someone else.
        let other = table.allow_everywhere(one(app("a.b", 2)));
        assert_eq!(other, Err(AppLinkError::Taken(db.clone())));
        table.forget_device(&PeerKey::from_bytes([1; 32]));
        assert_eq!(AppLinkTable::from_json(&table.to_json()), Ok(table.clone()));
        assert!(!table.deny_everywhere(&app("a.b", 2), &db));
        assert!(table.deny_everywhere(&app("a.b", 1), &db));
        // As an Athena from before wrote it.
        assert!(
            !String::from_utf8(table.to_json())
                .unwrap()
                .contains("everywhere")
        );
    }

    #[test]
    fn what_is_stored_is_read_back_and_what_is_not_right_is_refused() {
        let mut table = AppLinkTable::default();
        table.allow(link(app("a.b", 1), 1, "db")).unwrap();
        assert_eq!(AppLinkTable::from_json(&table.to_json()), Ok(table.clone()));
        let device = Principal::peer(PeerKey::from_bytes([1; 32]));
        let mut wrong = table.clone();
        wrong.links[0].app = device.clone();
        let mut twice = table.clone();
        twice.links.push(twice.links[0].clone());
        for wrong in [wrong.to_json(), twice.to_json(), b"{".to_vec()] {
            assert!(AppLinkTable::from_json(&wrong).is_err());
        }
        assert_eq!(
            table.allow(link(device, 1, "db")),
            Err(AppLinkError::NotAnApp)
        );
    }
}
