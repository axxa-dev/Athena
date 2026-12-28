//! Pairing two devices that are near each other: numeric comparison with a commitment, the way Bluetooth's Secure Connections
//! pair two devices that both have a screen.
//!
//! The transport already proves each side's key (the encrypted connection is made to and from a key, not an address). What it
//! cannot prove is that the key on the other end is the device in front of the person: a device on the same network could
//! answer in place of the real one and speak to both. So both screens show the same five numbers (0 to 99), made from both
//! keys and from a fresh random number of each side, each screen in an order of its own. The person taps the five, in an
//! order they choose, on one device, and the same order on the other: the devices are paired only when both sequences are
//! the same. Nothing is trusted on a press of "allow" alone: the person has to find, on the second screen, the numbers they
//! chose on the first, which a device in the middle cannot show them. The order the person taps adds nothing against a device
//! in the middle (the numbers already differ there); it makes a careless "same" impossible, as a sequence cannot be confirmed
//! by mistake.
//!
//! Why a device in the middle cannot make the two screens show the same numbers (except by a guess of about one in seventy
//! million, once per attempt): the
//! side that is asked (the responder) commits to its random number before it learns the other's, and the side that asks (the
//! initiator) gives its own before it learns the responder's. A device in the middle runs two ceremonies with two different
//! key pairs, so its two codes are made of different keys; to make them equal it would have to choose a number after seeing
//! the other side's, which the order forbids on both of its connections.
//!
//! No randomness is made here: the caller gives each side's number, from the operating system. Nothing here touches the
//! network or keeps anything.

use athena_api::{says, sentence};
/// How many numbers both screens show.
pub const COUNT: usize = 5;
/// Each number is below this.
pub const BELOW: u8 = 100;

const COMMIT: &str = "athena 2026 pairing commitment v1";
const CODE: &str = "athena 2026 pairing code v1";

/// The two keys of a ceremony, each a device's public key, in their roles: the one that asked, and the one that was asked.
/// The order is part of everything computed, so both sides must agree on who asked; the transport tells each side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parties {
    pub initiator: [u8; 32],
    pub responder: [u8; 32],
}

impl Parties {
    fn bound(&self, context: &str, nonces: &[&[u8; 32]]) -> blake3::Hasher {
        let mut hasher = blake3::Hasher::new_derive_key(context);
        hasher.update(&self.initiator);
        hasher.update(&self.responder);
        for nonce in nonces {
            hasher.update(*nonce);
        }
        hasher
    }
}

/// What the responder sends first: its random number, bound to both keys, hidden until it is revealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Commitment(pub [u8; 32]);

/// Which side of the ceremony a screen is on: each shows the numbers in an order of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Initiator,
    Responder,
}

/// The five numbers both screens show, and the order each shows them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    initiator: [u8; COUNT],
    responder: [u8; COUNT],
}

impl Numbers {
    fn of(parties: &Parties, initiator_nonce: &[u8; 32], responder_nonce: &[u8; 32]) -> Numbers {
        let mut stream = parties
            .bound(CODE, &[initiator_nonce, responder_nonce])
            .finalize_xof();
        let mut byte = || {
            let mut one = [0u8; 1];
            stream.fill(&mut one);
            one[0]
        };
        // Five different numbers below 100, each equally likely: a byte of 200 or more is drawn again.
        let mut chosen = Vec::with_capacity(COUNT);
        while chosen.len() < COUNT {
            let b = byte();
            if b >= 2 * BELOW {
                continue;
            }
            let number = b % BELOW;
            if !chosen.contains(&number) {
                chosen.push(number);
            }
        }
        let mut initiator: [u8; COUNT] = chosen.clone().try_into().unwrap_or([0; COUNT]);
        let mut responder = initiator;
        shuffle(&mut initiator, &mut byte);
        shuffle(&mut responder, &mut byte);
        // The two screens never show the same order: a person copying one screen's row onto the other has not chosen anything.
        if responder == initiator {
            responder.rotate_left(1);
        }
        Numbers {
            initiator,
            responder,
        }
    }

    /// The numbers in the order the screen on `role`'s side shows them.
    pub fn shown(&self, role: Role) -> [u8; COUNT] {
        match role {
            Role::Initiator => self.initiator,
            Role::Responder => self.responder,
        }
    }

    /// Whether `sequence` is a sequence a person could tap here: each of the five numbers once.
    pub fn is_sequence(&self, sequence: &[u8]) -> bool {
        sequence.len() == COUNT
            && self.initiator.iter().all(|n| sequence.contains(n))
            && sequence.iter().all(|n| self.initiator.contains(n))
    }
}

/// Fisher-Yates with bytes of the same stream; the small bias of a byte modulo five is no secret's: the order only has to differ.
fn shuffle(numbers: &mut [u8; COUNT], byte: &mut impl FnMut() -> u8) {
    for index in (1..COUNT).rev() {
        let other = usize::from(byte()) % (index + 1);
        numbers.swap(index, other);
    }
}

/// Whether two sequences tapped on the two devices pair them: both complete, and the same.
pub fn sequences_match(numbers: &Numbers, here: &[u8], there: &[u8]) -> bool {
    numbers.is_sequence(here) && here == there
}

/// The other side did not keep to the ceremony: what it revealed is not what it committed to, or a step came out of order.
/// Nothing is paired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingError {
    Broken,
}
says!(PairingError {
    Self::Broken => sentence!("the other device revealed a number it had not committed to"),
});

/// The side that asks. It learns the responder's commitment, gives its own number, and learns the code when the responder
/// reveals its number.
pub struct Initiator {
    parties: Parties,
    nonce: [u8; 32],
    commitment: Commitment,
}

impl Initiator {
    /// After the responder's `commitment` arrived: `nonce` is this side's fresh random number, sent next.
    pub fn new(parties: Parties, nonce: [u8; 32], commitment: Commitment) -> Self {
        Self {
            parties,
            nonce,
            commitment,
        }
    }

    /// The number this side sends, only after the commitment arrived.
    pub fn nonce(&self) -> [u8; 32] {
        self.nonce
    }

    /// The responder revealed its number: the numbers both screens show, when it is the number it committed to.
    pub fn numbers(self, revealed: [u8; 32]) -> Result<Numbers, PairingError> {
        let expected = commit(&self.parties, &revealed);
        // Compared as hashes, whose equality takes the same time whatever differs.
        if blake3::Hash::from(expected.0) != blake3::Hash::from(self.commitment.0) {
            return Err(PairingError::Broken);
        }
        Ok(Numbers::of(&self.parties, &self.nonce, &revealed))
    }
}

/// The side that is asked. It commits first, learns the initiator's number, then reveals its own.
pub struct Responder {
    parties: Parties,
    nonce: [u8; 32],
}

impl Responder {
    /// `nonce` is this side's fresh random number, kept secret until the initiator gave its own.
    pub fn new(parties: Parties, nonce: [u8; 32]) -> Self {
        Self { parties, nonce }
    }

    /// What is sent first.
    pub fn commitment(&self) -> Commitment {
        commit(&self.parties, &self.nonce)
    }

    /// The initiator's number arrived: the number to reveal now, and the numbers both screens show.
    pub fn reveal(self, initiator_nonce: [u8; 32]) -> ([u8; 32], Numbers) {
        let numbers = Numbers::of(&self.parties, &initiator_nonce, &self.nonce);
        (self.nonce, numbers)
    }
}

fn commit(parties: &Parties, nonce: &[u8; 32]) -> Commitment {
    let mut hasher = parties.bound(COMMIT, &[]);
    hasher.update(nonce);
    Commitment(*hasher.finalize().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(seed: u8) -> [u8; 32] {
        let mut bytes = [0u8; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = seed.wrapping_mul(31).wrapping_add(index as u8);
        }
        bytes
    }

    /// One honest ceremony: what each side computes.
    fn ceremony(
        parties: Parties,
        initiator_nonce: [u8; 32],
        responder_nonce: [u8; 32],
    ) -> (Numbers, Numbers) {
        let responder = Responder::new(parties, responder_nonce);
        let initiator = Initiator::new(parties, initiator_nonce, responder.commitment());
        let (revealed, responder_numbers) = responder.reveal(initiator.nonce());
        (initiator.numbers(revealed).unwrap(), responder_numbers)
    }

    fn set(numbers: [u8; COUNT]) -> Vec<u8> {
        let mut sorted = numbers.to_vec();
        sorted.sort_unstable();
        sorted
    }

    #[test]
    fn both_screens_show_the_same_five_numbers_each_in_its_own_order() {
        let parties = Parties {
            initiator: number(1),
            responder: number(2),
        };
        for seed in 0..50 {
            let (here, there) = ceremony(parties, number(seed), number(seed.wrapping_add(100)));
            assert_eq!(here, there);
            let (first, second) = (here.shown(Role::Initiator), here.shown(Role::Responder));
            assert_eq!(set(first), set(second));
            assert_ne!(
                first, second,
                "the two screens show the numbers in different orders"
            );
            let mut distinct = set(first);
            distinct.dedup();
            assert_eq!(distinct.len(), COUNT);
            assert!(first.iter().all(|n| *n < BELOW));
        }
    }

    #[test]
    fn only_the_same_complete_sequence_on_both_devices_pairs_them() {
        let parties = Parties {
            initiator: number(1),
            responder: number(2),
        };
        let (numbers, _) = ceremony(parties, number(3), number(4));
        let shown = numbers.shown(Role::Responder);
        let chosen = [shown[2], shown[0], shown[4], shown[1], shown[3]];
        assert!(sequences_match(&numbers, &chosen, &chosen));
        let mut other = chosen;
        other.swap(0, 1);
        assert!(!sequences_match(&numbers, &chosen, &other), "another order");
        assert!(
            !sequences_match(&numbers, &chosen[..4], &chosen[..4]),
            "not all five"
        );
        let foreign = [chosen[0], chosen[1], chosen[2], chosen[3], 255];
        assert!(
            !sequences_match(&numbers, &foreign, &foreign),
            "a number not shown"
        );
        let twice = [chosen[0], chosen[0], chosen[1], chosen[2], chosen[3]];
        assert!(!sequences_match(&numbers, &twice, &twice), "a number twice");
    }

    #[test]
    fn a_responder_cannot_change_its_number_after_seeing_the_initiators() {
        let parties = Parties {
            initiator: number(1),
            responder: number(2),
        };
        let responder = Responder::new(parties, number(4));
        let initiator = Initiator::new(parties, number(3), responder.commitment());
        assert_eq!(initiator.numbers(number(9)), Err(PairingError::Broken));
    }

    #[test]
    fn a_device_in_the_middle_shows_two_different_sets_unless_it_guesses() {
        // The computer and the phone each speak to the middle, which has its own key.
        let (computer, phone, middle) = (number(1), number(2), number(7));
        let to_computer = Parties {
            initiator: computer,
            responder: middle,
        };
        let to_phone = Parties {
            initiator: middle,
            responder: phone,
        };
        let mut same = 0;
        for attempt in 0..2000u32 {
            let seed = (attempt % 250) as u8;
            let (computer_numbers, _) = ceremony(to_computer, number(10), number(seed));
            let (_, phone_numbers) = ceremony(to_phone, number(seed.wrapping_add(1)), number(20));
            if set(computer_numbers.shown(Role::Initiator))
                == set(phone_numbers.shown(Role::Responder))
            {
                same += 1;
            }
        }
        // About one in seventy million: two thousand attempts are expected to find none.
        assert_eq!(same, 0);
    }

    #[test]
    fn the_roles_are_part_of_the_numbers() {
        let ab = Parties {
            initiator: number(1),
            responder: number(2),
        };
        let ba = Parties {
            initiator: number(2),
            responder: number(1),
        };
        assert_ne!(
            ceremony(ab, number(3), number(4)).0,
            ceremony(ba, number(3), number(4)).0
        );
    }
}
