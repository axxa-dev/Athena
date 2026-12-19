//! One local terminal typeface. Never part of a profile or sent to a peer.
use std::{io::Read, path::Path};

pub const LIMIT: usize = 16 * 1024 * 1024;
const FILE: &str = "terminal.font";

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| "Cannot open the font file.")?;
    if !file
        .metadata()
        .is_ok_and(|info| info.is_file() && info.len() <= LIMIT as u64)
    {
        return Err("Choose a font file up to 16 MiB.".into());
    }
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read the font file.")?;
    if bytes.len() > LIMIT {
        return Err("Choose a font file up to 16 MiB.".into());
    }
    Ok(bytes)
}

pub fn saved(home: &Path) -> Option<Vec<u8>> {
    read(&home.join(FILE)).ok()
}

pub fn save(home: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::store::write(&home.join(FILE), bytes).map_err(|_| "Could not save this font.".into())
}
