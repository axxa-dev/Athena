//! One local terminal typeface. Never part of a profile or sent to a peer.
use athena_api::{Sentence, sentence};
use std::{io::Read, path::Path};

pub const LIMIT: usize = 16 * 1024 * 1024;
const FILE: &str = "terminal.font";

pub fn read(path: &Path) -> Result<Vec<u8>, Sentence> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| sentence!("Cannot open the font file."))?;
    if !file
        .metadata()
        .is_ok_and(|info| info.is_file() && info.len() <= LIMIT as u64)
    {
        return Err(sentence!("Choose a font file up to 16 MiB."));
    }
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| sentence!("Cannot read the font file."))?;
    if bytes.len() > LIMIT {
        return Err(sentence!("Choose a font file up to 16 MiB."));
    }
    Ok(bytes)
}

pub fn saved(home: &Path) -> Option<Vec<u8>> {
    read(&home.join(FILE)).ok()
}

pub fn save(home: &Path, bytes: &[u8]) -> Result<(), Sentence> {
    athena_net::store::write(&home.join(FILE), bytes)
        .map_err(|_| sentence!("Could not save this font."))
}
