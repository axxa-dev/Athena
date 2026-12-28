//! The key this app is known by to the phone's own `adbd`: an RSA key of 2048 bits, as ADB requires, kept in the app's private
//! folder, and the self-signed certificate made from it for TLS. Pairing gives `adbd` the public half; every later connection
//! proves the private half.
use athena_api::{says, sentence};
use base64::Engine;
use rsa::{
    PrivateKey,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey},
    traits::PublicKeyParts,
};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

/// The file's name in the folder.
pub const FILE: &str = "adbkey.pk8";
/// 2048 bits, the only size `adbd`'s key format holds, as 32-bit words.
const WORDS: usize = 64;

#[derive(Debug)]
pub enum KeyError {
    Io(std::io::Error),
    Corrupt,
    Make(String),
}
says!(KeyError {
    Self::Io(error) => sentence!("the ADB key could not be read or saved: {reason}", reason = error),
    Self::Corrupt => sentence!("the stored ADB key is not a valid key; it was left as it is"),
    Self::Make(reason) => sentence!("the ADB key could not be made: {reason}", reason = reason),
});
impl From<std::io::Error> for KeyError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// The key, its certificate and its public half in ADB's own encoding.
#[derive(Clone)]
pub struct AdbKey {
    private: PrivateKey,
    pkcs8: Vec<u8>,
    certificate: Vec<u8>,
    name: String,
}

impl AdbKey {
    /// The key kept in `directory`, made and saved (readable by this app only) the first time. `name` is what the phone's list
    /// of paired devices shows for it. A stored file that is not a key is never replaced: pairing again would be the only way out,
    /// and that is for the person to choose.
    pub fn load_or_create(directory: &Path, name: &str) -> Result<Self, KeyError> {
        let path = directory.join(FILE);
        let pkcs8 = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let made = generate()?;
                save(&path, &made)?;
                made
            }
            Err(error) => return Err(error.into()),
        };
        let private = PrivateKey::from_pkcs8_der(&pkcs8).map_err(|_| KeyError::Corrupt)?;
        let certificate = certificate(&private, &pkcs8)?;
        Ok(Self {
            private,
            pkcs8,
            certificate,
            name: name.to_owned(),
        })
    }

    /// The private key, PKCS #8 DER, for TLS.
    pub fn pkcs8(&self) -> &[u8] {
        &self.pkcs8
    }

    /// The self-signed certificate, DER, for TLS.
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    /// The public half as `adbd` stores it (`android_pubkey.c`): base64 of the 524-byte key structure, a space, the name and a
    /// terminating NUL.
    pub fn adb_public(&self) -> Vec<u8> {
        let public = self.private.to_public_key();
        let n = words(&public.n_bytes());
        let exponent = public
            .e_bytes()
            .iter()
            .fold(0u32, |value, byte| (value << 8) | u32::from(*byte));
        let mut structure = Vec::with_capacity(524);
        structure.extend_from_slice(&(WORDS as u32).to_le_bytes());
        structure.extend_from_slice(&n0inv(n[0]).to_le_bytes());
        for word in n {
            structure.extend_from_slice(&word.to_le_bytes());
        }
        for word in montgomery_rr(&n) {
            structure.extend_from_slice(&word.to_le_bytes());
        }
        structure.extend_from_slice(&exponent.to_le_bytes());
        let mut out = base64::engine::general_purpose::STANDARD
            .encode(&structure)
            .into_bytes();
        out.push(b' ');
        out.extend_from_slice(self.name.as_bytes());
        out.push(0);
        out
    }

    /// The answer to `adbd`'s AUTH token when it asks without TLS (a phone whose ADB listens on a plain TCP port): the
    /// token signed as a SHA-1 digest, PKCS #1 v1.5, which is what `adbd` checks.
    pub fn sign_token(&self, token: &[u8]) -> Result<Vec<u8>, KeyError> {
        // The DER prefix of a SHA-1 DigestInfo; the token stands where the digest would.
        const SHA1_PREFIX: [u8; 15] = [
            0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04,
            0x14,
        ];
        let scheme = rsa::Pkcs1v15Sign {
            hash_len: Some(token.len()),
            prefix: SHA1_PREFIX.to_vec().into_boxed_slice(),
        };
        self.private
            .sign(scheme, token)
            .map_err(|error| KeyError::Make(error.to_string()))
    }
}

/// The modulus as 32-bit words, least significant first, from its big-endian bytes.
fn words(big_endian: &[u8]) -> [u32; WORDS] {
    let mut out = [0u32; WORDS];
    for (index, byte) in big_endian.iter().rev().enumerate().take(WORDS * 4) {
        out[index / 4] |= u32::from(*byte) << (8 * (index % 4));
    }
    out
}

/// `-1 / n0 mod 2^32`, the Montgomery constant `adbd`'s verifier wants.
fn n0inv(n0: u32) -> u32 {
    // Newton's iteration doubles the correct low bits each round; an odd n0 is its own inverse to 3 bits.
    let mut inverse = n0;
    for _ in 0..5 {
        inverse = inverse.wrapping_mul(2u32.wrapping_sub(n0.wrapping_mul(inverse)));
    }
    inverse.wrapping_neg()
}

/// `R² mod n` for `R = 2^(32·L)`, by doubling 1 that many times modulo `n` (which is below `R`).
fn montgomery_rr<const L: usize>(n: &[u32; L]) -> [u32; L] {
    let mut value = [0u32; L];
    value[0] = 1;
    for _ in 0..(64 * L) {
        let mut carry = 0u32;
        for word in value.iter_mut() {
            let next = *word >> 31;
            *word = (*word << 1) | carry;
            carry = next;
        }
        // value < n < R before the doubling, so 2·value < 2n: one subtraction brings it back below n. When the doubling
        // carried out of R, the true value is at least R > n, and the wrapping subtraction gives the right result.
        if carry == 1 || !below(&value, n) {
            let mut borrow = 0u64;
            for (word, m) in value.iter_mut().zip(n) {
                let difference = u64::from(*word)
                    .wrapping_sub(u64::from(*m))
                    .wrapping_sub(borrow);
                *word = difference as u32;
                borrow = (difference >> 63) & 1;
            }
        }
    }
    value
}

fn below<const L: usize>(a: &[u32; L], b: &[u32; L]) -> bool {
    for index in (0..L).rev() {
        if a[index] != b[index] {
            return a[index] < b[index];
        }
    }
    false
}

fn generate() -> Result<Vec<u8>, KeyError> {
    let mut random = SystemRandom;
    let key = PrivateKey::new(&mut random, WORDS * 32)
        .map_err(|error| KeyError::Make(error.to_string()))?;
    Ok(key
        .to_pkcs8_der()
        .map_err(|error| KeyError::Make(error.to_string()))?
        .as_bytes()
        .to_vec())
}

/// Written to a new file beside the final one, readable by this app only, and moved into place: a key is never half written.
fn save(path: &Path, bytes: &[u8]) -> Result<(), KeyError> {
    let partial: PathBuf = path.with_extension("partial");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&partial, path)?;
    Ok(())
}

/// One DER element: `tag`, its length, `content`.
fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let length = content.len();
    if length < 0x80 {
        out.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let first = bytes
            .iter()
            .position(|b| *b != 0)
            .unwrap_or(bytes.len() - 1);
        out.push(0x80 | (bytes.len() - first) as u8);
        out.extend_from_slice(&bytes[first..]);
    }
    out.extend_from_slice(content);
    out
}

/// A certificate for the key, as `adbd` takes it (it reads only the public key): X.509 v3, self-signed with SHA-256 and RSA,
/// subject and issuer `CN=00`, valid from 1970 to 2048.
fn certificate(private: &PrivateKey, pkcs8: &[u8]) -> Result<Vec<u8>, KeyError> {
    // sha256WithRSAEncryption, 1.2.840.113549.1.1.11, with NULL parameters.
    let algorithm = der(
        0x30,
        &[
            der(
                0x06,
                &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b],
            ),
            vec![0x05, 0x00],
        ]
        .concat(),
    );
    // CN (2.5.4.3) = "00".
    let name = der(
        0x30,
        &der(
            0x31,
            &der(
                0x30,
                &[der(0x06, &[0x55, 0x04, 0x03]), der(0x0c, b"00")].concat(),
            ),
        ),
    );
    let validity = der(
        0x30,
        &[der(0x17, b"700101000000Z"), der(0x17, b"480101000000Z")].concat(),
    );
    let public = private
        .to_public_key()
        .to_public_key_der()
        .map_err(|error| KeyError::Make(error.to_string()))?;
    let to_sign = der(
        0x30,
        &[
            der(0xa0, &der(0x02, &[2])),
            der(0x02, &[1]),
            algorithm.clone(),
            name.clone(),
            validity,
            name,
            public.as_bytes().to_vec(),
        ]
        .concat(),
    );
    let signer = ring::signature::RsaKeyPair::from_pkcs8(pkcs8)
        .map_err(|error| KeyError::Make(error.to_string()))?;
    let mut signature = vec![0u8; signer.public().modulus_len()];
    signer
        .sign(
            &ring::signature::RSA_PKCS1_SHA256,
            &ring::rand::SystemRandom::new(),
            &to_sign,
            &mut signature,
        )
        .map_err(|_| KeyError::Make("the certificate could not be signed".to_owned()))?;
    let mut bits = vec![0u8];
    bits.extend_from_slice(&signature);
    Ok(der(0x30, &[to_sign, algorithm, der(0x03, &bits)].concat()))
}

/// The operating system's random source, for the RSA key generator.
struct SystemRandom;

impl rsa::rand_core::TryRng for SystemRandom {
    type Error = std::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        crate::fill_random(dest);
        Ok(())
    }
}

impl rsa::rand_core::TryCryptoRng for SystemRandom {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_made_once_kept_private_and_read_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let first = AdbKey::load_or_create(dir.path(), "Athena").unwrap();
        let again = AdbKey::load_or_create(dir.path(), "Athena").unwrap();
        assert_eq!(first.pkcs8(), again.pkcs8());
        assert_eq!(first.adb_public(), again.adb_public());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(!dir.path().join("adbkey.partial").exists());
    }

    #[test]
    fn the_public_half_has_adbds_layout() {
        let dir = tempfile::tempdir().unwrap();
        let key = AdbKey::load_or_create(dir.path(), "Athena").unwrap();
        let public = key.adb_public();
        assert!(public.ends_with(b" Athena\0"));
        let encoded = &public[..public.len() - b" Athena\0".len()];
        let structure = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap();
        assert_eq!(structure.len(), 524);
        assert_eq!(u32::from_le_bytes(structure[0..4].try_into().unwrap()), 64);
        let n0inv = u32::from_le_bytes(structure[4..8].try_into().unwrap());
        let n0 = u32::from_le_bytes(structure[8..12].try_into().unwrap());
        assert_eq!(
            n0.wrapping_mul(n0inv),
            u32::MAX,
            "n0inv * n0 must be -1 mod 2^32"
        );
        assert_eq!(
            u32::from_le_bytes(structure[520..524].try_into().unwrap()),
            65537
        );
    }

    #[test]
    fn r_squared_is_computed_exactly() {
        // One word: R = 2^32, so R² mod n = 2^64 mod n, which u128 gives directly.
        for n in [0xffff_fffbu32, 0x8000_0001, 0xdead_beef | 1] {
            assert_eq!(
                montgomery_rr(&[n])[0] as u128,
                (1u128 << 64) % n as u128,
                "n = {n:#x}"
            );
        }
        // Two words: R = 2^64, R² mod n = 2^128 mod n; 2^128 = (2^128 - 1) + 1.
        let n = 0xffff_ffff_0000_0001u64 | 0x1234_5678_0000_0000;
        let expected = ((u128::MAX % n as u128) + 1) % n as u128;
        let got = montgomery_rr(&[n as u32, (n >> 32) as u32]);
        assert_eq!((got[0] as u128) | ((got[1] as u128) << 32), expected);
    }

    #[test]
    fn the_certificate_carries_the_keys_public_half() {
        let dir = tempfile::tempdir().unwrap();
        let key = AdbKey::load_or_create(dir.path(), "Athena").unwrap();
        let public = key.private.to_public_key().to_public_key_der().unwrap();
        let certificate = key.certificate();
        assert_eq!(certificate[0], 0x30);
        assert!(
            certificate
                .windows(public.as_bytes().len())
                .any(|w| w == public.as_bytes())
        );
    }

    #[test]
    fn a_stored_file_that_is_not_a_key_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), b"not a key").unwrap();
        assert!(matches!(
            AdbKey::load_or_create(dir.path(), "Athena"),
            Err(KeyError::Corrupt)
        ));
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"not a key");
    }
}
