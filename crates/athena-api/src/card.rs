//! What a device says about itself when it knocks or answers: a name a person chose and, if they chose one, a small
//! picture.
//!
//! A card comes from the other side, which may be a stranger: the host reads it before it knows whether the caller is
//! allowed anything, so that the person asked to allow it sees who asks. So it is plain, bounded data. The picture
//! travels as raw pixels of one fixed size, never as a file to decode: a receiver only checks a length, and no image
//! decoder ever sees bytes from another device. A card that breaks a bound is dropped whole ([`Card::checked`]); it is
//! never trimmed into something the sender did not send.
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};

/// The side of the picture that travels, in pixels.
pub const PICTURE_SIDE: u32 = 64;
/// Bytes of a travelling picture: straight RGBA, row by row.
pub const PICTURE_BYTES: usize = (PICTURE_SIDE * PICTURE_SIDE * 4) as usize;
/// The longest name, in characters.
pub const MAX_NAME: usize = 40;
/// The side of the picture a device keeps of itself, in pixels: what a change of picture carries, so that the device shows
/// itself as sharply as if the picture had been chosen on it.
pub const KEPT_SIDE: u32 = 128;
/// Bytes of a kept picture: straight RGBA, row by row.
pub const KEPT_BYTES: usize = (KEPT_SIDE * KEPT_SIDE * 4) as usize;

/// A name and an optional picture, as they travel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub name: String,
    /// [`PICTURE_BYTES`] of RGBA, in standard base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

impl Card {
    /// A card from a name and, optionally, [`PICTURE_BYTES`] of RGBA. `None` when the name is empty after trimming or
    /// either breaks its bound.
    pub fn new(name: &str, rgba: Option<&[u8]>) -> Option<Card> {
        let card = Card {
            name: name.trim().to_owned(),
            picture: rgba.map(|pixels| BASE64_STANDARD.encode(pixels)),
        };
        card.checked()
    }

    /// This card if every bound holds: a name of 1 to [`MAX_NAME`] characters with no control character, and a picture
    /// that is exactly [`PICTURE_BYTES`] once decoded. A picture that fails drops the whole card.
    pub fn checked(self) -> Option<Card> {
        let name = self.name.trim();
        let count = name.chars().count();
        if count == 0 || count > MAX_NAME || name.chars().any(char::is_control) {
            return None;
        }
        if let Some(picture) = &self.picture {
            // Base64 of PICTURE_BYTES is a fixed length: anything else is refused before decoding.
            if picture.len() != PICTURE_BYTES.div_ceil(3) * 4 {
                return None;
            }
            if BASE64_STANDARD.decode(picture).ok()?.len() != PICTURE_BYTES {
                return None;
            }
        }
        Some(Card {
            name: name.to_owned(),
            picture: self.picture,
        })
    }

    /// The picture's pixels, [`PICTURE_SIDE`] square, straight RGBA; `None` without one or when it is not whole.
    pub fn pixels(&self) -> Option<Vec<u8>> {
        let bytes = BASE64_STANDARD.decode(self.picture.as_ref()?).ok()?;
        (bytes.len() == PICTURE_BYTES).then_some(bytes)
    }
}

/// What a device asks of another that lets it in ([`ALPN_CARD`](crate::ALPN_CARD)): be called this, or wear this picture.
/// One frame; after `Picture { present: true }` exactly [`KEPT_BYTES`] of straight RGBA follow on the stream, raw, so that
/// no image decoder ever sees bytes from another device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Change {
    Name { name: String },
    Picture { present: bool },
}

impl Change {
    /// This change if its bound holds: a name as [`Card::checked`] keeps one, trimmed.
    pub fn checked(self) -> Option<Change> {
        match self {
            Change::Name { name } => {
                Card::new(&name, None).map(|card| Change::Name { name: card.name })
            }
            picture @ Change::Picture { .. } => Some(picture),
        }
    }
}

/// The answer to a [`Change`] that was kept: who the device says it is from now on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changed {
    pub card: Card,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_name_is_bounded_as_a_card_is() {
        assert_eq!(
            Change::Name {
                name: "  Desk ".into()
            }
            .checked(),
            Some(Change::Name {
                name: "Desk".into()
            })
        );
        assert_eq!(Change::Name { name: " ".into() }.checked(), None);
        assert_eq!(
            Change::Name {
                name: "a\nb".into()
            }
            .checked(),
            None
        );
        assert_eq!(
            Change::Name {
                name: "x".repeat(MAX_NAME + 1)
            }
            .checked(),
            None
        );
        let json = serde_json::to_string(&Change::Picture { present: false }).unwrap();
        assert_eq!(json, r#"{"picture":{"present":false}}"#);
        assert!(serde_json::from_str::<Change>(r#"{"name":{"name":"a","extra":1}}"#).is_err());
    }

    #[test]
    fn a_card_keeps_a_trimmed_name_and_a_whole_picture() {
        let pixels = vec![7u8; PICTURE_BYTES];
        let card = Card::new("  Alex's laptop ", Some(&pixels)).unwrap();
        assert_eq!(card.name, "Alex's laptop");
        assert_eq!(card.pixels(), Some(pixels));
        assert_eq!(Card::new("Laptop", None).unwrap().pixels(), None);
    }

    #[test]
    fn a_card_that_breaks_a_bound_is_dropped_whole() {
        assert!(Card::new("   ", None).is_none());
        assert!(Card::new(&"x".repeat(MAX_NAME + 1), None).is_none());
        assert!(Card::new("a\nb", None).is_none());
        assert!(Card::new("Laptop", Some(&[0u8; 12])).is_none());
        let not_base64 = Card {
            name: "Laptop".into(),
            picture: Some("!".repeat(PICTURE_BYTES.div_ceil(3) * 4)),
        };
        assert!(not_base64.checked().is_none());
        // A name of exactly the limit, counted in characters and not bytes, is kept.
        assert!(Card::new(&"é".repeat(MAX_NAME), None).is_some());
    }

    #[test]
    fn a_card_with_its_picture_fits_one_control_frame() {
        let card = Card::new(&"é".repeat(MAX_NAME), Some(&vec![255u8; PICTURE_BYTES])).unwrap();
        let hello = crate::message::Hello {
            version: 1,
            card: Some(card),
        };
        assert!(crate::frame::encode(&hello).is_ok());
    }
}
