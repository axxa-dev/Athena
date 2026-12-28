//! Bounded, length-prefixed control frames: a big-endian `u32` length and that many bytes of JSON.
//!
//! The length is checked before a byte of the body is read, so a caller cannot make a host
//! allocate more than [`MAX_FRAME`].
use crate::{says, sentence};
use serde::{Serialize, de::DeserializeOwned};

/// The largest body a control frame may carry: room for a [`Card`](crate::card::Card) with its picture.
pub const MAX_FRAME: usize = 32 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    Size,
    Invalid,
}
says!(FrameError {
    Self::Size => sentence!("frame is empty or larger than {most} bytes", most = MAX_FRAME),
    Self::Invalid => sentence!("frame is not valid for this message"),
});

/// `value` as a frame: its length, then its JSON.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, FrameError> {
    let body = serde_json::to_vec(value).map_err(|_| FrameError::Invalid)?;
    if body.is_empty() || body.len() > MAX_FRAME {
        return Err(FrameError::Size);
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// The body length a header announces, if it is one this host will read.
pub fn body_len(header: [u8; 4]) -> Result<usize, FrameError> {
    let length = u32::from_be_bytes(header) as usize;
    if length == 0 || length > MAX_FRAME {
        return Err(FrameError::Size);
    }
    Ok(length)
}

/// A message from a body already read. Fields the message does not name are an error.
pub fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, FrameError> {
    serde_json::from_slice(body).map_err(|_| FrameError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Hello;

    #[test]
    fn a_message_survives_a_round_trip() {
        let frame = encode(&Hello {
            version: 1,
            card: None,
        })
        .unwrap();
        let header = [frame[0], frame[1], frame[2], frame[3]];
        assert_eq!(body_len(header).unwrap(), frame.len() - 4);
        assert_eq!(
            decode::<Hello>(&frame[4..]).unwrap(),
            Hello {
                version: 1,
                card: None
            }
        );
    }

    #[test]
    fn a_header_announcing_too_much_or_nothing_is_refused_before_any_read() {
        assert_eq!(body_len(0u32.to_be_bytes()), Err(FrameError::Size));
        assert_eq!(
            body_len(((MAX_FRAME + 1) as u32).to_be_bytes()),
            Err(FrameError::Size)
        );
        assert_eq!(body_len(u32::MAX.to_be_bytes()), Err(FrameError::Size));
        assert!(body_len((MAX_FRAME as u32).to_be_bytes()).is_ok());
    }

    #[test]
    fn unknown_fields_are_an_error() {
        assert_eq!(
            decode::<Hello>(br#"{"version":1,"sneaky":true}"#),
            Err(FrameError::Invalid)
        );
    }
}
