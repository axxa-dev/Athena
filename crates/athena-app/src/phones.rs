//! The phones this computer knows: each by the key its connect code named, with the code to dial it again, the name and
//! picture it showed last, and when it was last reached. Kept as `phones.json`.
//!
//! The name and the picture are the device's own: what is kept here is only what it said last, shown while it is away. It
//! is never edited here. To change them, the device is asked (`Desk::rename_phone`), and what it answers is kept.
use crate::parse_connect_code;
use athena_api::{Card, card::PICTURE_BYTES};
use athena_api::{Sentence, sentence};
use athena_net::store;
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "phones.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phone {
    /// The phone's whole key, as hexadecimal.
    pub key: String,
    /// The connect code last used: the key and where the phone listened.
    pub code: String,
    pub name: String,
    /// 64 pixels square, straight RGBA, base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Read from a file written before 2026-12-14, when a picture could be given to a device here: the device's own was
    /// then kept aside in `remote_picture`, and is shown again ([`Phones::load`]). Never written.
    #[serde(default, skip_serializing)]
    pictured_here: bool,
    #[serde(default, skip_serializing)]
    remote_picture: Option<String>,
    /// What it last said it lets this device do, by the names it used (`shell` for a computer's commands, `adb_tunnel`
    /// for a phone's ADB): what kind of device it is, known without asking it again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<String>,
    /// When it last answered, in seconds since the epoch; 0 for never.
    #[serde(default)]
    pub seen: u64,
    /// Connected by itself whenever it is reachable, until the person disconnects it here (as Peersus does with its devices).
    #[serde(default = "yes")]
    pub auto: bool,
    /// Both people saw the same pairing code on the two screens: the phone lets this device use its ADB until either side
    /// unpairs. A phone only added (by its connect code, or found on the network) is not paired yet.
    #[serde(default)]
    pub paired: bool,
    /// Its person gave its key here, in a connect code, and it was not only heard announcing itself: whoever answers as
    /// that key is the device they meant.
    #[serde(default)]
    pub given: bool,
}

fn yes() -> bool {
    true
}

impl Phone {
    pub(crate) fn has_dns(&self) -> bool {
        self.code.split_once('@').is_some_and(|(_, addresses)| {
            addresses
                .split(',')
                .any(|address| address.parse::<std::net::SocketAddr>().is_err())
        })
    }

    pub fn pixels(&self) -> Option<Vec<u8>> {
        let encoded = self.picture.as_ref()?;
        if encoded.len() != PICTURE_BYTES.div_ceil(3) * 4 {
            return None;
        }
        let bytes = BASE64_STANDARD.decode(encoded).ok()?;
        (bytes.len() == PICTURE_BYTES).then_some(bytes)
    }

    /// A computer: it runs commands for this device, and has no ADB to offer.
    pub fn is_computer(&self) -> bool {
        let offers = |name: &str| self.offers.iter().any(|offer| offer == name);
        offers("shell") && !offers("adb_tunnel")
    }

    /// The short form of the key a person reads: its first eight characters.
    pub fn short_key(&self) -> &str {
        self.key.get(..8).unwrap_or(&self.key)
    }
}

pub struct Phones {
    path: PathBuf,
}

impl Phones {
    pub fn new(home: &Path) -> Self {
        Self {
            path: home.join(FILE),
        }
    }

    pub fn list(&self) -> Vec<Phone> {
        self.load().unwrap_or_default()
    }

    pub(crate) fn load(&self) -> Result<Vec<Phone>, Sentence> {
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                let mut phones: Vec<Phone> =
                    serde_json::from_slice(&bytes).map_err(Sentence::quoted)?;
                for phone in phones.iter_mut().filter(|phone| phone.pictured_here) {
                    phone.picture = phone.remote_picture.take();
                    phone.pictured_here = false;
                }
                // A device that has not answered was once kept as "Device 0123".
                for phone in &mut phones {
                    // Kept before it was noted who gave its key: an announcement always comes with an address, so a key
                    // alone was typed.
                    phone.given |= !phone.code.contains('@');
                    if let Some(start) = phone.name.strip_prefix("Device ")
                        && start.len() == 4
                        && phone.key.starts_with(start)
                    {
                        phone.name = start.to_owned();
                    }
                }
                Ok(phones)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(Sentence::quoted(e)),
        }
    }

    /// Presence, an answer and the CLI can update the same file concurrently. Lock a stable
    /// sibling, not the file replaced by the atomic save. Never overwrite an unreadable cache.
    fn for_update(&self) -> Result<(std::fs::File, Vec<Phone>), Sentence> {
        let lock = store::lock(&self.path.with_extension("lock")).map_err(Sentence::quoted)?;
        Ok((lock, self.load()?))
    }

    fn save(&self, phones: &[Phone]) -> Result<(), Sentence> {
        let bytes = serde_json::to_vec_pretty(phones).map_err(Sentence::quoted)?;
        store::write(&self.path, &bytes).map_err(Sentence::quoted)
    }

    /// Remember the phone a connect code names, or update the code of one already known. Its key.
    pub fn add(&self, code: &str) -> Result<String, Sentence> {
        self.keep(code, true)
    }

    fn keep(&self, code: &str, given: bool) -> Result<String, Sentence> {
        let (key, _) = parse_connect_code(code)?;
        let key = key.to_string();
        let (_lock, mut phones) = self.for_update()?;
        match phones.iter_mut().find(|phone| phone.key == key) {
            Some(phone) => {
                phone.code = code.trim().to_owned();
                phone.given |= given;
            }
            None => phones.push(Phone {
                // Until it says its own: the start of its key, which is also what a command takes.
                name: key[..4].to_owned(),
                key: key.clone(),
                code: code.trim().to_owned(),
                picture: None,
                pictured_here: false,
                remote_picture: None,
                offers: Vec::new(),
                seen: 0,
                auto: true,
                paired: false,
                given,
            }),
        }
        self.save(&phones)?;
        Ok(key)
    }

    /// Discovery can refresh numeric addresses, but must never erase a DNS name the
    /// person supplied, even if it was added after the discovery snapshot was taken.
    pub(crate) fn refresh_local(&self, key: &str, code: &str) -> Result<(), Sentence> {
        let (_lock, mut phones) = self.for_update()?;
        let Some(phone) = phones.iter_mut().find(|phone| phone.key == key) else {
            return Ok(());
        };
        if phone.code == code || phone.has_dns() {
            return Ok(());
        }
        phone.code = code.to_owned();
        self.save(&phones)
    }

    /// Remember a phone found on this network, by the code made from its announcement, shown by the name it announced until
    /// it answers. Its key.
    pub fn add_found(&self, code: &str, name: &str) -> Result<String, Sentence> {
        let key = self.keep(code, false)?;
        let name = name.trim();
        if !name.is_empty() {
            self.change(&key, |phone| {
                if phone.seen == 0 {
                    phone.name = name.to_owned();
                }
            })?;
        }
        Ok(key)
    }

    /// The device with this key. Nothing is kept of one that is not known, unlike by [`Phones::find`], which takes the words
    /// of a person.
    pub fn get(&self, key: &str) -> Result<Phone, Sentence> {
        let mut phones = self.load()?.into_iter();
        phones
            .find(|phone| phone.key == key)
            .ok_or(sentence!("that device is not known here"))
    }

    /// The phone `what` names: its name (without case), a start of its key, or a connect code (remembered then).
    pub fn find(&self, what: &str) -> Result<Phone, Sentence> {
        let what = what.trim();
        let phones = self.list();
        // A whole key is never taken for a name: a device may call itself by the key of another.
        let whole_key = what.len() == 64 && what.bytes().all(|b| b.is_ascii_hexdigit());
        if !whole_key && let Some(phone) = phones.iter().find(|p| p.name.eq_ignore_ascii_case(what))
        {
            return Ok(phone.clone());
        }
        let by_key: Vec<&Phone> = phones
            .iter()
            .filter(|p| what.len() >= 4 && p.key.starts_with(&what.to_lowercase()))
            .collect();
        match by_key.as_slice() {
            [one] => return Ok((*one).clone()),
            [] => {}
            _ => {
                return Err(sentence!(
                    "`{what}` starts the key of more than one device",
                    what = what.to_string()
                ));
            }
        }
        if parse_connect_code(what).is_ok() {
            let key = self.add(what)?;
            return self
                .list()
                .into_iter()
                .find(|p| p.key == key)
                .ok_or(sentence!("the device was not kept"));
        }
        Err(sentence!(
            "no device is called `{what}`: give its name, the start of its key, or its connect code",
            what = what.to_string()
        ))
    }

    fn change(&self, key: &str, edit: impl FnOnce(&mut Phone)) -> Result<(), Sentence> {
        let (_lock, mut phones) = self.for_update()?;
        let phone = phones
            .iter_mut()
            .find(|phone| phone.key == key)
            .ok_or(sentence!("that device is not known here"))?;
        edit(phone);
        self.save(&phones)
    }

    /// What the phone said about itself when it answered: its name and picture replace the ones kept.
    pub fn answered(&self, key: &str, card: Option<&Card>, at: u64) -> Result<(), Sentence> {
        self.change(key, |phone| {
            phone.seen = at;
            // Presence and invalid cards have no update. A valid card with no photo removes it.
            let Some(card) = card.cloned().and_then(Card::checked) else {
                return;
            };
            phone.name = card.name;
            phone.picture = card.picture;
        })
    }

    /// What the device said it lets this one do, when it was asked (see [`Phone::offers`]). One that offers something
    /// lets this device in, by a pairing or by a grant made there: it is not one still to be paired.
    pub fn offered(&self, key: &str, offers: &[String]) -> Result<(), Sentence> {
        self.change(key, |phone| {
            phone.offers = offers.to_vec();
            if !offers.is_empty() {
                phone.paired = true;
            }
        })
    }

    /// Whether the phone is paired with this device (see [`Phone::paired`]).
    pub fn set_paired(&self, key: &str, paired: bool) -> Result<(), Sentence> {
        self.change(key, |phone| phone.paired = paired)
    }

    /// Whether the phone is connected by itself when it is reachable (see [`Phone::auto`]).
    pub fn set_auto(&self, key: &str, auto: bool) -> Result<(), Sentence> {
        self.change(key, |phone| phone.auto = auto)
    }

    pub fn forget(&self, key: &str) -> Result<(), Sentence> {
        let (_lock, mut phones) = self.for_update()?;
        let before = phones.len();
        phones.retain(|phone| phone.key != key);
        if phones.len() == before {
            return Err(sentence!("that device is not known here"));
        }
        // What an extension may do there goes first: should the device ever come back, it comes as a new one.
        if let Some(home) = self.path.parent() {
            let extensions = crate::extensions::Extensions::open(home);
            extensions.take_back(crate::extensions::Whose::Device(Some(key)))?;
        }
        self.save(&phones)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> String {
        let id = athena_net::SecretKey::generate().public();
        let key: String = id.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        format!("{key}@10.0.0.5:4000")
    }

    #[test]
    fn a_whole_key_finds_its_device_and_not_one_that_is_called_by_it() {
        let home = tempfile::tempdir().unwrap();
        let phones = Phones::new(home.path());
        let impostor = phones.add(&code()).unwrap();
        let wanted = phones.add(&code()).unwrap();
        let mut list = phones.list();
        list.iter_mut().find(|p| p.key == impostor).unwrap().name = wanted.clone();
        phones.save(&list).unwrap();
        assert_eq!(phones.list()[0].name, wanted);
        assert_eq!(phones.find(&wanted).unwrap().key, wanted);
        assert_eq!(phones.find(&wanted.to_uppercase()).unwrap().key, wanted);

        // Nor when the device of that key is not known any more.
        phones.forget(&wanted).unwrap();
        assert!(
            phones
                .find(&wanted)
                .map_or(true, |phone| phone.key != impostor)
        );
    }

    #[test]
    fn a_phone_is_found_by_name_key_or_code_and_is_called_what_it_says() {
        let home = tempfile::tempdir().unwrap();
        let phones = Phones::new(home.path());
        let code = code();
        let key = phones.add(&code).unwrap();
        assert_eq!(phones.find(&key[..6]).unwrap().key, key);

        phones
            .answered(&key, Card::new("NX809J", None).as_ref(), 10)
            .unwrap();
        assert_eq!(phones.find("nx809j").unwrap().key, key);

        // It was renamed, there: the next answer says so, and the old name finds nothing.
        phones
            .answered(&key, Card::new("Red phone", None).as_ref(), 11)
            .unwrap();
        let phone = phones.find("Red phone").unwrap();
        assert_eq!((phone.name.as_str(), phone.seen), ("Red phone", 11));
        assert!(phones.find("nx809j").is_err());

        // A code for a phone not known yet is remembered when it is named.
        let other = self::code();
        let found = phones.find(&other).unwrap();
        assert_eq!(phones.list().len(), 2);
        phones.forget(&found.key).unwrap();
        assert!(phones.find("nothing").is_err());
    }

    #[test]
    fn a_device_that_has_not_answered_is_called_the_start_of_its_key() {
        let home = tempfile::tempdir().unwrap();
        let phones = Phones::new(home.path());
        let secret = athena_net::SecretKey::generate();
        let key = athena_net::peer_key(secret.public()).to_string();
        phones.add(&key).unwrap();
        assert_eq!(phones.list()[0].name, key[..4]);
        assert!(phones.list()[0].given);
        // As it was kept before.
        let mut kept = phones.list();
        kept[0].name = format!("Device {}", &key[..4]);
        kept[0].given = false;
        phones.save(&kept).unwrap();
        assert_eq!(phones.list()[0].name, key[..4]);
        assert!(phones.list()[0].given, "a key alone was typed");
        // A name it gave itself is its own, whatever it is.
        kept[0].name = "Device room".to_owned();
        phones.save(&kept).unwrap();
        assert_eq!(phones.list()[0].name, "Device room");
    }

    #[test]
    fn an_unreadable_store_is_not_replaced_when_adding_a_phone() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join(FILE);
        std::fs::write(&path, b"[{").unwrap();
        assert!(Phones::new(home.path()).add(&code()).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"[{");
    }

    #[test]
    fn cached_photo_survives_silence_but_not_an_explicit_removal() {
        let home = tempfile::tempdir().unwrap();
        let phones = Phones::new(home.path());
        let key = phones.add(&code()).unwrap();
        let pixels = vec![51; PICTURE_BYTES];
        let photo = Card::new("Phone", Some(&pixels)).unwrap();
        phones.answered(&key, Some(&photo), 1).unwrap();
        phones.answered(&key, None, 2).unwrap();
        let read = || Phones::new(home.path()).find(&key).unwrap().pixels();
        assert_eq!(read().as_ref(), Some(&pixels));
        let invalid = Card {
            name: "Phone".into(),
            picture: Some("bad".into()),
        };
        phones.answered(&key, Some(&invalid), 3).unwrap();
        assert_eq!(read().as_ref(), Some(&pixels));
        phones
            .answered(&key, Card::new("Phone", None).as_ref(), 4)
            .unwrap();
        assert_eq!(read(), None);
    }

    #[test]
    fn a_file_from_when_a_picture_could_be_given_here_shows_the_devices_own_again() {
        let home = tempfile::tempdir().unwrap();
        let (key, _) = parse_connect_code(&code()).unwrap();
        let encoded = |colour: u8| BASE64_STANDARD.encode(vec![colour; PICTURE_BYTES]);
        let stored = serde_json::json!([{
            "key": key.to_string(),
            "code": format!("{key}@10.0.0.5:4000"),
            "name": "Given here",
            "named_here": true,
            "picture": encoded(1),
            "pictured_here": true,
            "remote_picture": encoded(2),
            "seen": 5,
            "paired": true,
        }]);
        std::fs::write(home.path().join(FILE), stored.to_string()).unwrap();
        let phones = Phones::new(home.path());
        assert_eq!(phones.list()[0].pixels().unwrap()[0], 2);
        // The name given here stays until the device says its own, which then replaces it; nothing of the old fields is
        // written back.
        phones
            .answered(&key.to_string(), Card::new("NX", None).as_ref(), 6)
            .unwrap();
        assert_eq!(phones.list()[0].name, "NX");
        let written = std::fs::read_to_string(home.path().join(FILE)).unwrap();
        assert!(
            !written.contains("_here") && !written.contains("remote_picture"),
            "{written}"
        );
    }
}
