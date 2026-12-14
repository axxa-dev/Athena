//! Messages of the pairing protocol ([`ALPN_PAIR`](crate::protocol::ALPN_PAIR)), in the order they are sent on one stream.
//!
//! The device that asks (the initiator) opens the stream; the device that is asked (the responder) answers. The numbers and
//! the code are computed by `athena_core::pairing`; this is only what crosses the network.
//!
//! ```text
//! initiator                         responder
//!   Ask { card }            ──▶
//!                           ◀──     Commit { commitment }
//!   Nonce { nonce }         ──▶
//!                           ◀──     Reveal { nonce }
//!        (both screens show the same five numbers, each in its own order; the person taps them in an order they
//!         choose on one device, then in the same order on the other)
//!   Decision { sequence }   ◀─▶     Decision { sequence }
//! ```
//!
//! Each side sends the sequence its person tapped as soon as it is complete (or none: they cancelled) and waits for the
//! other's. The devices are paired only when both sequences are complete and the same.
//!
//! [`Unpair`](Opening::Unpair) is the other thing a stream may open with: a device that is paired says it no longer is, and the
//! other side forgets it. It is answered by the stream closing.
use crate::card::Card;
use serde::{Deserialize, Serialize};

/// How a pairing stream opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Opening {
    /// Pair with the responder; the card is shown with the code.
    Ask {
        version: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Card>,
    },
    /// Forget the pairing with the device that sends this.
    Unpair,
}

/// What follows the opening, each in its place in the order above.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Step {
    /// The responder's random number, hidden: a keyed hash of it bound to both keys.
    Commit { commitment: [u8; 32] },
    /// The initiator's random number, sent only after the commitment arrived.
    Nonce { nonce: [u8; 32] },
    /// The responder's random number, revealed only after the initiator's arrived.
    Reveal { nonce: [u8; 32] },
    /// The five numbers in the order this side's person tapped them; none when they cancelled.
    Decision {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sequence: Option<Vec<u8>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Card>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame;

    #[test]
    fn every_step_survives_a_frame_and_an_unknown_one_does_not() {
        for step in [
            Step::Commit {
                commitment: [7; 32],
            },
            Step::Nonce { nonce: [1; 32] },
            Step::Reveal { nonce: [2; 32] },
            Step::Decision {
                sequence: Some(vec![4, 41, 7, 93, 12]),
                card: None,
            },
        ] {
            let bytes = frame::encode(&step).unwrap();
            assert_eq!(frame::decode::<Step>(&bytes[4..]).unwrap(), step);
        }
        assert!(frame::decode::<Step>(br#"{"grant":{}}"#).is_err());
        assert_eq!(
            frame::decode::<Opening>(&frame::encode(&Opening::Unpair).unwrap()[4..]).unwrap(),
            Opening::Unpair
        );
    }
}
