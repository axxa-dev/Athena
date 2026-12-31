//! Athena's permission model, with nothing that touches the outside world.
//!
//! Deny by default. A grant belongs to a [`Principal`] (a remote device's key, or a local app
//! bound to the certificate that signed it), names one capability, and has a lifetime. Whatever
//! holds this table asks it before every privileged step and again whenever it changes.
pub mod app_links;
pub mod audit;
pub mod grants;
pub mod pairing;
pub mod principal;
pub mod services;

pub use app_links::{AppEverywhere, AppLink, AppLinkError, AppLinkTable};
pub use audit::{AuditEntry, AuditLog, Outcome};
pub use grants::{Decision, Deny, Grant, GrantTable, Lifetime, MAX_GRANTS, TableError};
pub use principal::{Cert, PeerKey, Principal};
pub use services::{Service, ServiceError, ServiceTable};
