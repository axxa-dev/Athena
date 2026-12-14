//! SPAKE2 over edwards25519, exactly as BoringSSL computes it (`crypto/curve25519/spake25519.cc`), because that is what `adbd`
//! and the `adb` client use to pair: a different variant of the same idea would agree with nothing.
//!
//! The two parties share a password and end with the same 64-byte key, or with different keys when the passwords differ; the
//! messages they exchange say nothing about the password to someone who watches them.
//!
//! Where BoringSSL's arithmetic is on full 256-bit integers and this crate's scalars are reduced modulo the group order `l`,
//! the same points come out by the reasoning written at each step.
use curve25519_dalek::{
    constants::ED25519_BASEPOINT_TABLE,
    edwards::{CompressedEdwardsY, EdwardsPoint},
    scalar::Scalar,
};
use ring::digest;

/// The point the first party (BoringSSL's "alice") masks its message with, decoded from a hash: it may have a part of small
/// order.
const M: [u8; 32] = [
    0x5a, 0xda, 0x7e, 0x4b, 0xf6, 0xdd, 0xd9, 0xad, 0xb6, 0x62, 0x6d, 0x32, 0x13, 0x1c, 0x6b, 0x5c,
    0x51, 0xa1, 0xe3, 0x47, 0xa3, 0x47, 0x8f, 0x53, 0xcf, 0xcf, 0x44, 0x1b, 0x88, 0xee, 0xd1, 0x2e,
];
/// The point the second party ("bob") masks with.
const N: [u8; 32] = [
    0x10, 0xe3, 0xdf, 0x0a, 0xe3, 0x7d, 0x8e, 0x7a, 0x99, 0xb5, 0xfe, 0x74, 0xb4, 0x46, 0x72, 0x10,
    0x3d, 0xbd, 0xdc, 0xbd, 0x06, 0xaf, 0x68, 0x0d, 0x71, 0x32, 0x9a, 0x11, 0x69, 0x3b, 0xc7, 0x78,
];

/// Which side of the exchange this is. The `adb` client is the first, `adbd` the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    First,
    Second,
}

/// The peer's message is not a point of the curve.
#[derive(Debug, thiserror::Error)]
#[error("the other side sent a message that is not a point of the curve")]
pub struct BadMessage;

/// One run of the exchange, after this side's message is made and before the peer's is read.
pub struct Spake2 {
    role: Role,
    my_name: Vec<u8>,
    their_name: Vec<u8>,
    /// `x`; BoringSSL keeps `8x`, which the steps below multiply in where it matters.
    private: Scalar,
    password_hash: [u8; 64],
    /// `h(password) / 8 mod l`, see [`masked_by`].
    password_part: Scalar,
    message: [u8; 32],
}

fn point(bytes: &[u8; 32]) -> EdwardsPoint {
    // Both constants are points of the curve: the hash that made them was taken again until it decoded.
    CompressedEdwardsY(*bytes)
        .decompress()
        .expect("the SPAKE2 constants are points of the curve")
}

/// `h(password) · P`, as BoringSSL computes it. Its password scalar is `s' = s + k·l` with `s = h(password) mod l` and `k` chosen
/// so that `8 | s'`; for `P = P_l + T` (`P_l` of order `l`, `T` of order dividing 8) that gives `s'·P = s·P_l`. Here `8P = 8·P_l`
/// has order `l`, so `(s · 8⁻¹ mod l) · 8P = s·P_l`: the same point.
fn masked_by(constant: &[u8; 32], password_part: Scalar) -> EdwardsPoint {
    point(constant).mul_by_cofactor() * password_part
}

impl Spake2 {
    /// Start an exchange as `role`, under `my_name` and `their_name` (the exact bytes the other side uses, terminating NUL
    /// included for ADB), with the shared `password` and 64 bytes of `randomness` from a secure source.
    pub fn start(
        role: Role,
        my_name: &[u8],
        their_name: &[u8],
        password: &[u8],
        randomness: [u8; 64],
    ) -> Self {
        let private = Scalar::from_bytes_mod_order_wide(&randomness);
        // BoringSSL multiplies by the cofactor (8x) so that the small-order part of the peer's point is cleared later. `B` has
        // order `l`, so 8x·B is (x·B)·8.
        let public = (ED25519_BASEPOINT_TABLE * &private).mul_by_cofactor();
        let digest = digest::digest(&digest::SHA512, password);
        let mut password_hash = [0u8; 64];
        password_hash.copy_from_slice(digest.as_ref());
        let password_part =
            Scalar::from_bytes_mod_order_wide(&password_hash) * Scalar::from(8u8).invert();
        let mask = masked_by(if role == Role::First { &M } else { &N }, password_part);
        let message = (public + mask).compress().to_bytes();
        Self {
            role,
            my_name: my_name.to_vec(),
            their_name: their_name.to_vec(),
            private,
            password_hash,
            password_part,
            message,
        }
    }

    /// This side's message, to be sent to the other.
    pub fn message(&self) -> [u8; 32] {
        self.message
    }

    /// The shared key, from the other side's message.
    pub fn finish(self, theirs: &[u8; 32]) -> Result<[u8; 64], BadMessage> {
        let masked = CompressedEdwardsY(*theirs).decompress().ok_or(BadMessage)?;
        let mask = masked_by(
            if self.role == Role::First { &N } else { &M },
            self.password_part,
        );
        let peer = masked - mask;
        // BoringSSL: (8x)·Q, the whole integer 8x. x·(8Q) is the same point, and 8Q has order dividing l.
        let shared = (peer.mul_by_cofactor() * self.private)
            .compress()
            .to_bytes();
        let mut transcript = digest::Context::new(&digest::SHA512);
        let mut part = |bytes: &[u8]| {
            transcript.update(&(bytes.len() as u64).to_le_bytes());
            transcript.update(bytes);
        };
        match self.role {
            Role::First => {
                part(&self.my_name);
                part(&self.their_name);
                part(&self.message);
                part(theirs);
            }
            Role::Second => {
                part(&self.their_name);
                part(&self.my_name);
                part(theirs);
                part(&self.message);
            }
        }
        part(&shared);
        part(&self.password_hash);
        let mut key = [0u8; 64];
        key.copy_from_slice(transcript.finish().as_ref());
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENT: &[u8] = b"adb pair client\0";
    const SERVER: &[u8] = b"adb pair server\0";

    fn pair(first: &[u8], second: &[u8]) -> ([u8; 64], [u8; 64]) {
        let a = Spake2::start(Role::First, CLIENT, SERVER, first, [7; 64]);
        let b = Spake2::start(Role::Second, SERVER, CLIENT, second, [9; 64]);
        let (to_b, to_a) = (a.message(), b.message());
        (a.finish(&to_a).unwrap(), b.finish(&to_b).unwrap())
    }

    #[test]
    fn the_same_password_gives_both_sides_the_same_key_and_another_password_does_not() {
        let (a, b) = pair(b"123456", b"123456");
        assert_eq!(a, b);
        let (a, b) = pair(b"123456", b"654321");
        assert_ne!(a, b);
    }

    #[test]
    fn the_constants_have_a_part_of_small_order_which_the_mask_leaves_out() {
        // If M had no torsion, 8⁻¹·8·M would be M itself; the mask must not depend on that.
        let m = point(&M);
        let inv8 = Scalar::from(8u8).invert();
        let prime_part = m.mul_by_cofactor() * inv8;
        assert!(prime_part.is_torsion_free());
        assert_eq!((prime_part - m).mul_by_cofactor(), EdwardsPoint::default());
    }

    #[test]
    fn a_message_that_is_not_a_point_is_refused() {
        let a = Spake2::start(Role::First, CLIENT, SERVER, b"1", [1; 64]);
        // About half of all y are not the y of a point; the first such small one stands for them.
        let not_a_point = (2u8..)
            .map(|y| {
                let mut bytes = [0u8; 32];
                bytes[0] = y;
                bytes
            })
            .find(|bytes| CompressedEdwardsY(*bytes).decompress().is_none())
            .unwrap();
        assert!(a.finish(&not_a_point).is_err());
    }
}
