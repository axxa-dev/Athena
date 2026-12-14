//! The cards other devices showed when they last knocked, kept so that a list of allowed computers shows names and faces
//! and not only keys, and this device's own card, given in every answer.
//!
//! A card is what the other side says about itself: it is shown as theirs, never trusted for a decision. The key the
//! handshake proved is still what every grant is made to. The store is bounded ([`MAX_CARDS`]): a stranger that knocks
//! with a new key each time only ever pushes out the cards seen longest ago. Saving is best effort: a card that is not
//! written is shown again at the device's next knock.
use athena_api::Card;
use athena_core::PeerKey;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// The file's name in the state directory.
pub const FILE: &str = "cards.json";
/// The most cards kept.
pub const MAX_CARDS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    card: Card,
    at: u64,
}

#[derive(Default)]
struct State {
    seen: BTreeMap<String, Seen>,
    own: Option<Card>,
}

pub(crate) struct Cards {
    state: Mutex<State>,
    path: Option<PathBuf>,
}

impl Cards {
    pub(crate) fn in_memory() -> Self {
        Self {
            state: Mutex::new(State::default()),
            path: None,
        }
    }

    /// The cards kept in `directory`. A file that cannot be read starts an empty store: cards come back at the next knock.
    pub(crate) fn open(directory: &Path) -> Self {
        let path = directory.join(FILE);
        let seen: BTreeMap<String, Seen> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let seen = seen
            .into_iter()
            .filter_map(|(key, seen)| {
                let card = seen.card.checked()?;
                Some((key, Seen { card, at: seen.at }))
            })
            .collect();
        Self {
            state: Mutex::new(State { seen, own: None }),
            path: Some(path),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keep `card` for `key`, seen at `at`. `true` when what is shown changed.
    pub(crate) fn note(&self, key: &PeerKey, card: Card, at: u64) -> bool {
        let Some(card) = card.checked() else {
            return false;
        };
        let mut state = self.state();
        let key = key.to_string();
        let changed = state.seen.get(&key).is_none_or(|seen| seen.card != card);
        state.seen.insert(key, Seen { card, at });
        while state.seen.len() > MAX_CARDS {
            let Some(oldest) = state
                .seen
                .iter()
                .min_by_key(|(_, seen)| seen.at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            state.seen.remove(&oldest);
        }
        if changed {
            self.save(&state.seen);
        }
        changed
    }

    pub(crate) fn card(&self, key: &PeerKey) -> Option<Card> {
        self.state()
            .seen
            .get(&key.to_string())
            .map(|seen| seen.card.clone())
    }

    pub(crate) fn set_own(&self, card: Option<Card>) {
        self.state().own = card.and_then(Card::checked);
    }

    pub(crate) fn own(&self) -> Option<Card> {
        self.state().own.clone()
    }

    fn save(&self, seen: &BTreeMap<String, Seen>) {
        let Some(path) = &self.path else {
            return;
        };
        let directory = path.parent().unwrap_or(Path::new("."));
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(directory)?;
            let mut file = tempfile::NamedTempFile::new_in(directory)?;
            file.write_all(&serde_json::to_vec(seen).map_err(std::io::Error::other)?)?;
            file.persist(path).map_err(|e| e.error)?;
            Ok(())
        };
        if let Err(error) = write() {
            tracing::warn!("a device's card was not saved: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> PeerKey {
        PeerKey::from_bytes([byte; 32])
    }

    #[test]
    fn a_card_is_kept_across_runs_and_a_bad_one_is_not_kept() {
        let directory = tempfile::tempdir().unwrap();
        let cards = Cards::open(directory.path());
        assert!(cards.note(&key(1), Card::new("Laptop", None).unwrap(), 5));
        assert!(!cards.note(&key(1), Card::new("Laptop", None).unwrap(), 6));
        let broken = Card {
            name: String::new(),
            picture: None,
        };
        assert!(!cards.note(&key(2), broken, 7));
        let again = Cards::open(directory.path());
        assert_eq!(again.card(&key(1)).unwrap().name, "Laptop");
        assert!(again.card(&key(2)).is_none());
    }

    #[test]
    fn incoming_avatar_is_cached_per_peer_and_cleared_only_by_a_valid_card() {
        let directory = tempfile::tempdir().unwrap();
        let open = || Cards::open(directory.path());
        let photo = vec![63; athena_api::card::PICTURE_BYTES];
        let card = Card::new("Laptop", Some(&photo)).unwrap();
        assert!(open().note(&key(1), card, 1));
        let broken = Card {
            name: "Laptop".into(),
            picture: Some("bad".into()),
        };
        assert!(!open().note(&key(1), broken, 2));
        assert!(open().note(&key(2), Card::new("Laptop", None).unwrap(), 3));
        assert_eq!(open().card(&key(1)).unwrap().pixels(), Some(photo));
        assert!(open().note(&key(1), Card::new("Laptop", None).unwrap(), 4));
        assert_eq!(open().card(&key(1)).unwrap().pixels(), None);
    }

    #[test]
    fn the_store_forgets_the_card_seen_longest_ago() {
        let cards = Cards::in_memory();
        for n in 0..=MAX_CARDS as u8 {
            cards.note(
                &key(n),
                Card::new(&format!("pc {n}"), None).unwrap(),
                100 + u64::from(n),
            );
        }
        assert!(cards.card(&key(0)).is_none());
        assert!(cards.card(&key(MAX_CARDS as u8)).is_some());
    }
}
