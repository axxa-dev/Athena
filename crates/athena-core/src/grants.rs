//! The table of grants. Pure: the clock is passed in, nothing is read or written.
use crate::principal::Principal;
use athena_api::Capability;
use athena_api::{says, sentence};
use serde::{Deserialize, Serialize};

/// The most grants a table holds, so stored state and the work to check it stay bounded.
pub const MAX_GRANTS: usize = 256;

/// How long a grant lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Lifetime {
    /// Until it is revoked.
    Always,
    /// Until this moment, in seconds since the Unix epoch. At that second it is already over.
    Until { unix: u64 },
}

impl Lifetime {
    /// `seconds` from `now`.
    pub fn from_now(now: u64, seconds: u64) -> Self {
        Lifetime::Until {
            unix: now.saturating_add(seconds),
        }
    }

    /// Whether a grant of this lifetime still holds at `now`.
    pub fn holds_at(self, now: u64) -> bool {
        match self {
            Lifetime::Always => true,
            Lifetime::Until { unix } => now < unix,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub principal: Principal,
    pub capability: Capability,
    pub lifetime: Lifetime,
    /// When it was made, for the person reading the list.
    pub granted_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deny {
    /// Nothing was ever granted for this principal and capability.
    NoGrant,
    /// A grant existed and its time is over.
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(Deny),
}

impl Decision {
    pub fn is_allowed(self) -> bool {
        self == Decision::Allow
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum TableError {
    Full,
    Invalid(String),
    WrongAudience(Capability),
}
says!(TableError {
    Self::Full => sentence!("the table holds {most} grants; revoke one first", most = MAX_GRANTS),
    Self::Invalid(reason) => sentence!("the stored grants are not valid: {reason}", reason = reason),
    Self::WrongAudience(capability) => sentence!(
        "{capability} cannot be granted to this kind of party",
        capability = capability.to_string(),
    ),
});

/// Every grant, at most one per principal and capability.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantTable {
    grants: Vec<Grant>,
}

impl GrantTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// The table in `json`, as [`to_json`](Self::to_json) wrote it. A table over the size limit or
    /// with two grants for one pair is refused rather than trimmed.
    pub fn from_json(json: &[u8]) -> Result<Self, TableError> {
        let table: GrantTable =
            serde_json::from_slice(json).map_err(|e| TableError::Invalid(e.to_string()))?;
        if table.grants.len() > MAX_GRANTS {
            return Err(TableError::Invalid("too many grants".into()));
        }
        for (i, a) in table.grants.iter().enumerate() {
            if a.principal.audience() != a.capability.audience() {
                return Err(TableError::Invalid(format!(
                    "{} is not for this kind of party",
                    a.capability
                )));
            }
            if table.grants[..i]
                .iter()
                .any(|b| b.principal == a.principal && b.capability == a.capability)
            {
                return Err(TableError::Invalid("a grant is listed twice".into()));
            }
        }
        Ok(table)
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).expect("a grant table always serializes")
    }

    /// Make `grant`, replacing any earlier one for the same principal and capability.
    pub fn grant(&mut self, grant: Grant) -> Result<(), TableError> {
        if grant.principal.audience() != grant.capability.audience() {
            return Err(TableError::WrongAudience(grant.capability));
        }
        let existing = self
            .grants
            .iter()
            .position(|g| g.principal == grant.principal && g.capability == grant.capability);
        match existing {
            Some(index) => self.grants[index] = grant,
            None if self.grants.len() >= MAX_GRANTS => return Err(TableError::Full),
            None => self.grants.push(grant),
        }
        Ok(())
    }

    /// The stored lifetime, including expired grants. Absence and an unlimited grant are distinct.
    pub fn lifetime(&self, principal: &Principal, capability: Capability) -> Option<Lifetime> {
        // A capability of the other audience is never allowed, whatever the table holds.
        if principal.audience() != capability.audience() {
            return None;
        }
        self.grants
            .iter()
            .find(|g| &g.principal == principal && g.capability == capability)
            .map(|g| g.lifetime)
    }

    /// Whether `principal` may use `capability` at `now`. Deny unless a live grant says yes.
    pub fn check(&self, principal: &Principal, capability: Capability, now: u64) -> Decision {
        match self.lifetime(principal, capability) {
            None => Decision::Deny(Deny::NoGrant),
            Some(lifetime) if lifetime.holds_at(now) => Decision::Allow,
            Some(_) => Decision::Deny(Deny::Expired),
        }
    }

    /// Every capability `principal` may use at `now`.
    pub fn granted(&self, principal: &Principal, now: u64) -> Vec<Capability> {
        self.grants
            .iter()
            .filter(|g| &g.principal == principal && g.lifetime.holds_at(now))
            .map(|g| g.capability)
            .collect()
    }

    /// Seconds until the grant for this pair ends, or `None` if it never does (or does not exist).
    pub fn seconds_left(
        &self,
        principal: &Principal,
        capability: Capability,
        now: u64,
    ) -> Option<u64> {
        match self.lifetime(principal, capability)? {
            Lifetime::Always => None,
            Lifetime::Until { unix } => Some(unix.saturating_sub(now)),
        }
    }

    /// Take back one grant. `true` if there was one.
    pub fn revoke(&mut self, principal: &Principal, capability: Capability) -> bool {
        let before = self.grants.len();
        self.grants
            .retain(|g| !(&g.principal == principal && g.capability == capability));
        self.grants.len() != before
    }

    /// Take back everything granted to `principal`. How many there were.
    pub fn revoke_principal(&mut self, principal: &Principal) -> usize {
        let before = self.grants.len();
        self.grants.retain(|g| &g.principal != principal);
        before - self.grants.len()
    }

    /// Drop grants whose time is over. How many.
    pub fn prune(&mut self, now: u64) -> usize {
        let before = self.grants.len();
        self.grants.retain(|g| g.lifetime.holds_at(now));
        before - self.grants.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Grant> {
        self.grants.iter()
    }

    pub fn len(&self) -> usize {
        self.grants.len()
    }

    pub fn is_empty(&self) -> bool {
        self.grants.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::principal::{Cert, PeerKey};

    const CAP: Capability = Capability::AdbTunnel;
    const APP: Capability = Capability::LocalApi;

    fn peer(n: u8) -> Principal {
        Principal::peer(PeerKey::from_bytes([n; 32]))
    }

    fn grant(principal: Principal, lifetime: Lifetime) -> Grant {
        let capability = match principal.audience() {
            athena_api::Audience::Device => CAP,
            athena_api::Audience::App => APP,
        };
        Grant {
            principal,
            capability,
            lifetime,
            granted_at: 0,
        }
    }

    #[test]
    fn nothing_is_allowed_until_granted() {
        let table = GrantTable::new();
        assert_eq!(table.check(&peer(1), CAP, 0), Decision::Deny(Deny::NoGrant));
    }

    #[test]
    fn a_grant_is_for_one_principal_only() {
        let mut table = GrantTable::new();
        table.grant(grant(peer(1), Lifetime::Always)).unwrap();
        assert!(table.check(&peer(1), CAP, 0).is_allowed());
        assert!(!table.check(&peer(2), CAP, 0).is_allowed());
    }

    #[test]
    fn a_grant_ends_exactly_at_its_second() {
        let mut table = GrantTable::new();
        table
            .grant(grant(peer(1), Lifetime::Until { unix: 100 }))
            .unwrap();
        assert!(table.check(&peer(1), CAP, 99).is_allowed());
        assert_eq!(
            table.check(&peer(1), CAP, 100),
            Decision::Deny(Deny::Expired)
        );
        assert_eq!(table.seconds_left(&peer(1), CAP, 90), Some(10));
        assert_eq!(table.seconds_left(&peer(1), CAP, 500), Some(0));
    }

    #[test]
    fn granting_again_replaces_it_and_never_duplicates() {
        let mut table = GrantTable::new();
        table
            .grant(grant(peer(1), Lifetime::Until { unix: 10 }))
            .unwrap();
        table.grant(grant(peer(1), Lifetime::Always)).unwrap();
        assert_eq!(table.len(), 1);
        assert!(table.check(&peer(1), CAP, 1_000).is_allowed());
    }

    #[test]
    fn the_same_package_under_another_certificate_inherits_nothing() {
        let genuine = Principal::app(0, "dev.example.tool", Cert::from_bytes([1; 32]));
        let impostor = Principal::app(0, "dev.example.tool", Cert::from_bytes([2; 32]));
        let mut table = GrantTable::new();
        table
            .grant(grant(genuine.clone(), Lifetime::Always))
            .unwrap();
        assert!(table.check(&genuine, APP, 0).is_allowed());
        assert!(!table.check(&impostor, APP, 0).is_allowed());
    }

    #[test]
    fn the_same_signed_app_in_two_android_users_is_two_principals() {
        let cert = Cert::from_bytes([1; 32]);
        let owner = Principal::app(0, "dev.example.tool", cert);
        let work = Principal::app(10, "dev.example.tool", cert);
        let mut table = GrantTable::new();
        table.grant(grant(owner.clone(), Lifetime::Always)).unwrap();
        table.grant(grant(work.clone(), Lifetime::Always)).unwrap();
        assert_eq!(table.len(), 2);
        // Revoking in the work profile leaves the owner's grant alone, and the other way round.
        assert!(table.revoke(&work, APP));
        assert!(table.check(&owner, APP, 0).is_allowed());
        assert!(!table.check(&work, APP, 0).is_allowed());
        table.grant(grant(work.clone(), Lifetime::Always)).unwrap();
        assert_eq!(table.revoke_principal(&owner), 1);
        assert!(!table.check(&owner, APP, 0).is_allowed());
        assert!(table.check(&work, APP, 0).is_allowed());
    }

    #[test]
    fn an_app_principal_survives_storage_with_its_user() {
        let principal = Principal::app(10, "dev.example.tool", Cert::from_bytes([3; 32]));
        let mut table = GrantTable::new();
        table
            .grant(grant(principal.clone(), Lifetime::Always))
            .unwrap();
        let loaded = GrantTable::from_json(&table.to_json()).unwrap();
        assert!(loaded.check(&principal, APP, 0).is_allowed());
        assert!(
            !loaded
                .check(
                    &Principal::app(0, "dev.example.tool", Cert::from_bytes([3; 32])),
                    APP,
                    0
                )
                .is_allowed()
        );
    }

    #[test]
    fn revoking_takes_effect_at_once_and_reports_whether_anything_was_there() {
        let mut table = GrantTable::new();
        table.grant(grant(peer(1), Lifetime::Always)).unwrap();
        assert!(table.revoke(&peer(1), CAP));
        assert!(!table.revoke(&peer(1), CAP));
        assert!(!table.check(&peer(1), CAP, 0).is_allowed());
    }

    #[test]
    fn the_table_is_bounded() {
        let mut table = GrantTable::new();
        for n in 0..MAX_GRANTS {
            let mut bytes = [0u8; 32];
            bytes[..8].copy_from_slice(&(n as u64).to_be_bytes());
            table
                .grant(grant(
                    Principal::peer(PeerKey::from_bytes(bytes)),
                    Lifetime::Always,
                ))
                .unwrap();
        }
        assert_eq!(
            table.grant(grant(peer(255), Lifetime::Always)),
            Err(TableError::Full)
        );
        // Replacing one that exists is still fine when full.
        let first = table.iter().next().unwrap().principal.clone();
        assert!(table.grant(grant(first, Lifetime::Always)).is_ok());
    }

    #[test]
    fn prune_drops_only_what_is_over() {
        let mut table = GrantTable::new();
        table
            .grant(grant(peer(1), Lifetime::Until { unix: 10 }))
            .unwrap();
        table.grant(grant(peer(2), Lifetime::Always)).unwrap();
        assert_eq!(table.prune(10), 1);
        assert_eq!(table.len(), 1);
    }

    fn api_app() -> Principal {
        Principal::app(0, "dev.example.tool", Cert::from_bytes([1; 32]))
    }

    #[test]
    fn a_device_key_can_never_hold_the_local_api_and_an_app_can_never_hold_the_tunnel() {
        let mut table = GrantTable::new();
        let device = Grant {
            principal: peer(1),
            capability: Capability::LocalApi,
            lifetime: Lifetime::Always,
            granted_at: 0,
        };
        assert_eq!(
            table.grant(device),
            Err(TableError::WrongAudience(Capability::LocalApi))
        );
        let app = Grant {
            principal: api_app(),
            capability: Capability::AdbTunnel,
            lifetime: Lifetime::Always,
            granted_at: 0,
        };
        assert_eq!(
            table.grant(app),
            Err(TableError::WrongAudience(Capability::AdbTunnel))
        );
        assert!(table.is_empty());
    }

    #[test]
    fn a_grant_of_one_kind_never_admits_the_other_kind() {
        let mut table = GrantTable::new();
        table.grant(grant(peer(1), Lifetime::Always)).unwrap();
        table
            .grant(Grant {
                principal: api_app(),
                capability: Capability::LocalApi,
                lifetime: Lifetime::Always,
                granted_at: 0,
            })
            .unwrap();
        // The device holds the tunnel, the app holds the local API; neither is allowed what the other holds.
        assert!(table.check(&peer(1), Capability::AdbTunnel, 0).is_allowed());
        assert!(!table.check(&peer(1), Capability::LocalApi, 0).is_allowed());
        assert!(
            table
                .check(&api_app(), Capability::LocalApi, 0)
                .is_allowed()
        );
        assert!(
            !table
                .check(&api_app(), Capability::AdbTunnel, 0)
                .is_allowed()
        );
    }

    #[test]
    fn a_stored_table_that_crosses_the_kinds_is_refused() {
        let crossed = serde_json::json!({"grants":[{
            "principal": {"kind": "peer", "key": "01".repeat(32)},
            "capability": "local_api",
            "lifetime": {"kind": "always"},
            "granted_at": 0
        }]});
        assert!(matches!(
            GrantTable::from_json(crossed.to_string().as_bytes()),
            Err(TableError::Invalid(_))
        ));
    }

    #[test]
    fn stored_text_round_trips_and_a_damaged_table_is_refused_not_repaired() {
        let mut table = GrantTable::new();
        table
            .grant(grant(peer(1), Lifetime::Until { unix: 5 }))
            .unwrap();
        assert_eq!(GrantTable::from_json(&table.to_json()).unwrap(), table);
        assert!(GrantTable::from_json(b"{").is_err());
        assert!(GrantTable::from_json(br#"{"grants":[],"extra":1}"#).is_err());
        let twice = serde_json::json!({"grants":[table.iter().next().unwrap(), table.iter().next().unwrap()]});
        assert!(GrantTable::from_json(twice.to_string().as_bytes()).is_err());
    }
}
