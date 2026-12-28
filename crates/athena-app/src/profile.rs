//! Who this computer says it is: a name and, if the person chose one, a picture. Both travel to a phone in every knock
//! (a [`Card`]), so the person asked on the phone sees whose computer asks, and the list of allowed computers shows it.
//!
//! Kept in the state folder as `profile.json` (the name) and `profile.rgba` (the picture's [`SIDE`] square of raw pixels,
//! never decoded again once it was chosen). A computer reads the picture file itself (`picture.rs`); a phone's system
//! hands over pixels already made square.
use athena_api::{Card, card::PICTURE_SIDE};
use athena_api::{Sentence, sentence};
use athena_core::Principal;
use athena_net::{Permissions, permissions::OwnChange, store};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const NAME_FILE: &str = "profile.json";
pub const PICTURE_FILE: &str = "profile.rgba";
/// The side of a profile picture as it is kept, and as another device sends one it asks this one to wear.
pub const SIDE: u32 = athena_api::card::KEPT_SIDE;
/// Bytes of a kept picture: straight RGBA.
pub const PICTURE_BYTES: usize = athena_api::card::KEPT_BYTES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// [`SIDE`] square, straight RGBA.
    pub picture: Option<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    name: String,
}

impl Profile {
    /// The profile kept in `home`, or this computer's own name and no picture until the person sets one.
    pub fn load(home: &Path) -> Profile {
        Profile::load_or(home, default_name)
    }

    /// The profile kept in `home`, named `default` until the person names it.
    pub fn load_or(home: &Path, default: impl FnOnce() -> String) -> Profile {
        let name = std::fs::read(home.join(NAME_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
            .map(|stored| stored.name)
            .filter(|name| valid_name(name).is_ok())
            .unwrap_or_else(default);
        let picture = std::fs::read(home.join(PICTURE_FILE))
            .ok()
            .filter(|bytes| bytes.len() == PICTURE_BYTES);
        Profile { name, picture }
    }

    /// Change the name, after checking it is one a phone will show.
    pub fn set_name(home: &Path, name: &str) -> Result<(), Sentence> {
        let name = valid_name(name)?;
        let bytes = serde_json::to_vec(&Stored { name }).map_err(Sentence::quoted)?;
        store::write(&home.join(NAME_FILE), &bytes).map_err(Sentence::quoted)
    }

    /// Make the picture in the file at `path` the profile's.
    #[cfg(feature = "desktop")]
    pub fn set_picture_file(home: &Path, path: &Path) -> Result<(), Sentence> {
        let pixels = crate::picture::read(path)?;
        Profile::set_picture(home, &pixels)
    }

    /// Make `pixels`, [`SIDE`] square and straight RGBA, the profile's picture.
    pub fn set_picture(home: &Path, pixels: &[u8]) -> Result<(), Sentence> {
        if pixels.len() != PICTURE_BYTES {
            return Err(sentence!(
                "That picture is not the size a profile picture is kept at."
            ));
        }
        store::write(&home.join(PICTURE_FILE), pixels).map_err(Sentence::quoted)
    }

    pub fn clear_picture(home: &Path) -> Result<(), Sentence> {
        match std::fs::remove_file(home.join(PICTURE_FILE)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Sentence::quoted(e)),
        }
    }

    /// What travels: the name and the picture made small.
    pub fn card(&self) -> Option<Card> {
        let small = self
            .picture
            .as_ref()
            .and_then(|pixels| shrink(pixels, SIDE, PICTURE_SIDE));
        Card::new(&self.name, small.as_deref()).or_else(|| Card::new(&self.name, None))
    }
}

/// What [`keep_change`] kept.
pub struct Kept {
    /// The name changed: what announces this device says the new one.
    pub renamed: bool,
    /// What happened and who did it, for this device's person.
    pub words: String,
}

/// Keep what a device this one lets in asked it to be called or to wear (`athena_net::card_change`): in the profile in
/// `home`, and in what `permissions` says of this device from now on.
pub fn keep_change(
    home: &Path,
    permissions: &Permissions,
    who: &Principal,
    change: OwnChange,
) -> Result<Kept, Sentence> {
    // The name as this device says it: where none was ever chosen an app says its own default, not the one read here.
    let before = permissions
        .own_card()
        .map(|card| card.name)
        .unwrap_or_else(|| Profile::load(home).name);
    let by = permissions
        .card(who)
        .map(|card| card.name)
        .unwrap_or_else(|| "A paired device".to_owned());
    let (name, words) = match change {
        OwnChange::Name(name) => {
            Profile::set_name(home, &name)?;
            let words = format!("{by} named this device \u{201c}{name}\u{201d}");
            (name, words)
        }
        OwnChange::Picture(Some(pixels)) => {
            Profile::set_picture(home, &pixels)?;
            (
                before.clone(),
                format!("{by} gave this device a new picture"),
            )
        }
        OwnChange::Picture(None) => {
            Profile::clear_picture(home)?;
            (
                before.clone(),
                format!("{by} took this device's picture away"),
            )
        }
    };
    let picture = Profile::load(home).picture;
    let renamed = name != before;
    permissions.set_own_card(Profile { name, picture }.card());
    Ok(Kept { renamed, words })
}

/// `name` as it is kept, or why a phone would not show it.
pub(crate) fn valid_name(name: &str) -> Result<String, Sentence> {
    let name = name.trim();
    if Card::new(name, None).is_none() {
        return Err(sentence!(
            "A name is 1 to {most} characters, on one line.",
            most = athena_api::card::MAX_NAME
        ));
    }
    Ok(name.to_owned())
}

/// This computer's own name, as the system knows it, until the person gives another.
pub fn default_name() -> String {
    let from_file = |path: &str| {
        std::fs::read_to_string(path)
            .ok()
            .map(|text| text.trim().to_owned())
    };
    from_file("/proc/sys/kernel/hostname")
        .or_else(|| from_file("/etc/hostname"))
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .filter(|name| valid_name(name).is_ok())
        .unwrap_or_else(|| "Computer".to_owned())
}

/// `rgba`, `from` pixels square, made `to` pixels square (`to` at most `from`): each pixel the average of the block of
/// pixels it covers.
pub fn shrink(rgba: &[u8], from: u32, to: u32) -> Option<Vec<u8>> {
    if to == 0 || to > from || rgba.len() != (from * from * 4) as usize {
        return None;
    }
    let (from, to) = (from as usize, to as usize);
    let mut out = Vec::with_capacity(to * to * 4);
    for y in 0..to {
        let (top, bottom) = (y * from / to, ((y + 1) * from / to).max(y * from / to + 1));
        for x in 0..to {
            let (left, right) = (x * from / to, ((x + 1) * from / to).max(x * from / to + 1));
            let mut sum = [0u32; 4];
            for row in top..bottom {
                for column in left..right {
                    let at = (row * from + column) * 4;
                    for (total, value) in sum.iter_mut().zip(&rgba[at..at + 4]) {
                        *total += u32::from(*value);
                    }
                }
            }
            let count = ((bottom - top) * (right - left)) as u32;
            out.extend(sum.iter().map(|total| ((total + count / 2) / count) as u8));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_is_kept_and_travels_as_a_card() {
        let home = tempfile::tempdir().unwrap();
        let first = Profile::load(home.path());
        assert!(!first.name.is_empty());
        assert!(first.picture.is_none());
        assert!(Profile::set_name(home.path(), "  ").is_err());
        Profile::set_name(home.path(), " Mira's laptop ").unwrap();
        let named = Profile::load(home.path());
        assert_eq!(named.name, "Mira's laptop");
        assert_eq!(named.card().unwrap().picture, None);

        assert!(Profile::set_picture(home.path(), &[1, 2, 3]).is_err());
        Profile::set_picture(home.path(), &vec![9u8; PICTURE_BYTES]).unwrap();
        let pictured = Profile::load(home.path());
        assert_eq!(
            pictured.card().unwrap().pixels().map(|p| p.len()),
            Some(athena_api::card::PICTURE_BYTES)
        );
        Profile::clear_picture(home.path()).unwrap();
        assert!(Profile::load(home.path()).picture.is_none());
        let phone = Profile::load_or(tempfile::tempdir().unwrap().path(), || "Test phone".into());
        assert_eq!(phone.name, "Test phone");
    }

    #[test]
    fn a_picture_shrinks_by_averaging_what_each_pixel_covers() {
        let mut pixels = vec![0u8; 4 * 4 * 4];
        for (i, chunk) in pixels.chunks_mut(4).enumerate() {
            chunk.copy_from_slice(&[if i % 2 == 0 { 200 } else { 100 }, 0, 0, 255]);
        }
        let small = shrink(&pixels, 4, 2).unwrap();
        assert_eq!(small.len(), 2 * 2 * 4);
        assert_eq!(&small[..4], &[150, 0, 0, 255]);
        assert!(shrink(&pixels, 4, 8).is_none());
        assert!(shrink(&pixels[1..], 4, 2).is_none());
    }
}
