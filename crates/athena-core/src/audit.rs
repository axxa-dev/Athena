//! A bounded record of what was asked and what was decided, newest last.
use crate::{grants::Deny, principal::Principal};
use athena_api::Capability;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Allowed,
    /// A local application is waiting for a decision, not a rejected request.
    Waiting,
    Denied(Deny),
    /// A session that was allowed was cut off because the grant went away.
    Cut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub at: u64,
    pub principal: Principal,
    pub capability: Capability,
    pub outcome: Outcome,
}

/// Keeps the last `capacity` entries; older ones are dropped, never the new one.
#[derive(Debug)]
pub struct AuditLog {
    capacity: usize,
    entries: VecDeque<AuditEntry>,
}

impl AuditLog {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            entries: VecDeque::with_capacity(capacity.min(64)),
        }
    }

    pub fn record(&mut self, entry: AuditEntry) {
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    pub fn entries(&self) -> impl Iterator<Item = &AuditEntry> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::principal::PeerKey;

    #[test]
    fn the_log_never_grows_past_its_bound_and_keeps_the_newest() {
        let mut log = AuditLog::new(3);
        for at in 0..10 {
            log.record(AuditEntry {
                at,
                principal: Principal::peer(PeerKey::from_bytes([1; 32])),
                capability: Capability::AdbTunnel,
                outcome: Outcome::Allowed,
            });
        }
        assert_eq!(log.len(), 3);
        assert_eq!(
            log.entries().map(|e| e.at).collect::<Vec<_>>(),
            vec![7, 8, 9]
        );
    }
}
