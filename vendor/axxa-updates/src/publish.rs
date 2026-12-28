//! Makes a release out of the files that were built: gives each its name, lists them and signs the list. Nothing is sent
//! anywhere.
use crate::{Build, Digest, Kind, LIST, Publisher, SIGNATURE, name::is_plain};
use ed25519_dalek::{Signer, SigningKey};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A file as it was built.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Built {
    /// `linux`
    pub system: String,
    /// `x86_64`
    pub processor: String,
    /// Where it is. How it ends says of which [`Kind`] it is.
    pub path: PathBuf,
}
impl Built {
    /// Reads `linux:x86_64:path/to/file`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, ':').map(str::to_owned);
        let (system, processor, path) = (parts.next()?, parts.next()?, parts.next()?);
        Some(Self { system, processor, path: path.into() })
    }
}

/// An archive of these programs and other files, all in `folder`: each with its name, what is in it and whether it runs.
/// The same files give the same archive wherever and whenever it is made.
pub fn archive<'a>(folder: &str, files: impl IntoIterator<Item = (&'a str, &'a [u8], bool)>) -> io::Result<Vec<u8>> {
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best()));
    for (name, bytes, runs) in files {
        let mut header = tar::Header::new_gnu();
        header.set_mode(if runs { 0o755 } else { 0o644 });
        header.set_size(bytes.len() as u64);
        archive.append_data(&mut header, format!("{folder}/{name}"), bytes)?;
    }
    archive.into_inner()?.finish()
}

/// The public half of a key, which an application holds.
pub fn public_key(secret: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(secret).verifying_key().to_bytes()
}

/// Puts the files of a release in `out`, with their list, and its signature where there is a key to sign it with.
pub fn publish(
    product: &'static str,
    build: Build,
    secret: Option<&[u8; 32]>,
    built: &[Built],
    out: &Path,
) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let mut list = String::new();
    for one in built {
        let path = one.path.to_string_lossy();
        let kind = [Kind::Archive, Kind::Package].into_iter().find(|kind| path.ends_with(kind.ending()));
        let kind = kind.ok_or_else(|| wrong(format!("{path}: no archive and no package")))?;
        let file = build.file(product, &one.system, &one.processor, kind);
        let bytes = fs::read(&one.path).map_err(|error| wrong(format!("{path}: {error}")))?;
        list += &format!("{}  {file}\n", hash(&mut bytes.as_slice())?);
        if kind == Kind::Archive {
            // Unpacked by hand they are where the list says, so `sha256sum --check` finds them.
            let folder = file.strip_suffix(kind.ending()).unwrap_or(&file);
            for (name, hash) in inside(&bytes, folder)? {
                list += &format!("{hash}  {folder}/{name}\n");
            }
        }
        fs::write(out.join(&file), &bytes)?;
    }
    fs::write(out.join(LIST), &list)?;
    let Some(secret) = secret else { return Ok(()) };
    let text = Publisher::signed_text(product, list.as_bytes());
    let signature = SigningKey::from_bytes(secret).sign(&text).to_bytes();
    // As the application will read it: a mistake is found here and not by everybody.
    let publisher = Publisher { product, keys: Box::leak(Box::new([(build.channel, public_key(secret))])) };
    let signed = crate::Signed { list: list.into_bytes(), signature: signature.to_vec() };
    publisher.open(&signed).map_err(|refused| wrong(refused.to_string()))?;
    fs::write(out.join(SIGNATURE), signature)
}

/// The files in an archive, which all lie in `folder`.
fn inside(archive: &[u8], folder: &str) -> io::Result<Vec<(String, crate::Hash)>> {
    let mut found = Vec::new();
    for entry in tar::Archive::new(flate2::read::GzDecoder::new(archive)).entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().into_owned();
        if entry.header().entry_type().is_dir() {
            continue;
        }
        let name = path.trim_start_matches("./").strip_prefix(folder).and_then(|rest| rest.strip_prefix('/'));
        let name = name.filter(|name| entry.header().entry_type().is_file() && is_plain(name));
        let name = name.ok_or_else(|| wrong(format!("{path}: only files in the folder {folder} belong there")))?;
        found.push((name.to_owned(), hash(&mut entry)?));
    }
    Ok(found)
}

fn hash(of: &mut impl io::Read) -> io::Result<crate::Hash> {
    let mut digest = Digest::default();
    io::copy(of, &mut digest)?;
    Ok(digest.hash())
}
fn wrong(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}
