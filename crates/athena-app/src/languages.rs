//! The language everything is written in.
//!
//! English stands in the code as whole sentences ([`athena_api::sentence!`]). Every other language is a file, by the
//! English texts: published for each version on a branch of Athena's repository, or added by the person. A file changes
//! words and nothing else.
//!
//! What is wanted is what the person chose, else the language of their device. The file of that is fetched, and looked
//! for again once a day, as translations get better after a version is out. For English nothing is fetched, ever: a server
//! is asked for the list of languages only when the person wants to see it.
use crate::settings::Settings;
use athena_api::{Sentence, Words, languages, sentence};
use athena_net::web::{NotFetched, Web};
use languages::{
    Language, MAX_FILE_BYTES,
    kept::{Held, Kept, MAX_OFFER_BYTES, Offered, Published, Refusal},
};
use std::{
    io::Read,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime},
};
use tokio::sync::Notify;

/// The setting with the language the person chose. Without it their device's is wanted.
const SETTING: &str = "language";
/// The folder of the files, in the state folder.
const FOLDER: &str = "languages";
/// The version whose files are asked for.
const RELEASE: &str = env!("CARGO_PKG_VERSION");
const PUBLISHED: Published = Published {
    repository: "axxa-dev/Athena",
    branch: "languages",
    folder: "languages",
};
/// How old what is known of the published languages may get.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How old it may be when the person looks at the list.
const FRESH: Duration = Duration::from_secs(10 * 60);
/// How long nothing is asked after it did not work.
const PAUSE: Duration = Duration::from_secs(60 * 60);

/// The languages of this device, in the process that fetches them.
pub struct Languages {
    settings: Arc<Settings>,
    known: Mutex<Known>,
    /// Wakes [`Languages::follow`]: the person wants something that is not here.
    wants: Notify,
    changed: Box<dyn Fn() + Send + Sync>,
}

struct Known {
    kept: Kept,
    device: Option<Language>,
    words: Words,
    /// The person wants to see what there is now.
    asked: bool,
    /// The person wants these on this device, whatever is shown.
    orders: Vec<Language>,
    fetching: bool,
    failed: Option<Sentence>,
}

/// A language that can be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub about: Offered,
    /// Its file is on this device.
    pub here: bool,
    /// The person added it.
    pub added: bool,
    /// It was asked for and is on its way.
    pub coming: bool,
}

/// How it stands with the languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// What the person chose. `None` follows the device.
    pub chosen: Option<Language>,
    pub device: Option<Language>,
    /// What is written in now, which is English until the file of another one is here.
    pub shown: Language,
    /// Every language but English, by the name each has for itself.
    pub choices: Vec<Choice>,
    /// How many sentences there are, as far as that is known: what [`Offered::translated`] is counted against.
    pub sentences: u32,
    pub fetching: bool,
    /// Why nothing came, when it was asked for last.
    pub failed: Option<Sentence>,
}

/// The file that is shown, for another process that has the same folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Shown(Option<(Language, Option<String>, Option<String>)>);

impl Languages {
    /// The languages kept in the state folder `home`. `changed` is called whenever something of [`Languages::state`] is
    /// different.
    pub fn open(
        home: &Path,
        settings: Arc<Settings>,
        device: Option<Language>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let languages = Self {
            settings,
            known: Mutex::new(Known {
                kept: Kept::open(home.join(FOLDER), RELEASE),
                device,
                words: Words::ENGLISH,
                asked: false,
                orders: Vec::new(),
                fetching: false,
                failed: None,
            }),
            wants: Notify::new(),
            changed: Box::new(changed),
        };
        languages.read(&mut languages.known());
        languages
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn chosen(&self) -> Option<Language> {
        Language::parse(&self.settings.get(SETTING)?).ok()
    }

    fn wanted(&self, known: &Known) -> Language {
        self.chosen().or(known.device).unwrap_or(Language::ENGLISH)
    }

    /// Takes up the file of the language that is wanted, or English.
    fn read(&self, known: &mut Known) {
        let held = known.kept.shown(self.wanted(known));
        let text = held.and_then(|held| known.kept.text(held).ok());
        let words = text.and_then(|text| Words::read(&text).ok());
        known.words = words.unwrap_or_default();
    }

    /// What everything is written in now.
    pub fn words(&self) -> Words {
        self.known().words
    }

    /// Which file that is.
    pub fn shown(&self) -> Shown {
        let known = self.known();
        let held = known.kept.shown(self.wanted(&known));
        Shown(held.map(|held| {
            let about = &held.about;
            (about.language, held.release.clone(), about.sum.clone())
        }))
    }

    pub fn state(&self) -> State {
        let known = self.known();
        let offer = known.kept.offer();
        let mut choices: Vec<Choice> = Vec::new();
        let held = known.kept.held().iter().map(|held| Choice {
            about: held.about.clone(),
            here: true,
            added: held.added(),
            coming: known.orders.contains(&held.about.language),
        });
        let offered = offer.iter().flat_map(|offer| &offer.languages);
        let offered = offered.map(|about| Choice {
            about: about.clone(),
            here: false,
            added: false,
            coming: known.orders.contains(&about.language),
        });
        for choice in held.chain(offered) {
            // One that was added comes first, and is the one that is shown.
            if !choices
                .iter()
                .any(|other| other.about.language == choice.about.language)
            {
                choices.push(choice);
            }
        }
        choices.sort_by_cached_key(|choice| choice.about.name.to_lowercase());
        State {
            chosen: self.chosen(),
            device: known.device,
            shown: known.words.language(),
            choices,
            sentences: offer.map_or(0, |offer| offer.messages),
            fetching: known.fetching,
            failed: known.failed.clone(),
        }
    }

    /// The device has another language now.
    pub fn set_device(&self, device: Option<Language>) {
        let mut known = self.known();
        if known.device == device {
            return;
        }
        known.device = device;
        self.turned(known);
    }

    /// The person wants this language, or with `None` that of their device.
    pub fn choose(&self, language: Option<Language>) -> Result<(), Sentence> {
        let tag = language.as_ref().map(Language::tag);
        self.settings.set_all(&[(SETTING, tag)])?;
        self.turned(self.known());
        Ok(())
    }

    /// Another language is wanted.
    fn turned(&self, mut known: MutexGuard<'_, Known>) {
        known.failed = None;
        self.read(&mut known);
        drop(known);
        (self.changed)();
        self.wants.notify_one();
    }

    /// The person wants to know which languages there are. What was asked a moment ago is not asked again.
    pub fn look(&self) {
        let mut known = self.known();
        let age = known.kept.age(SystemTime::now());
        if known.fetching || age.is_some_and(|age| age < FRESH) {
            return;
        }
        known.asked = true;
        self.wants.notify_one();
    }

    /// Has the file of a language on this device, without writing anything in it.
    pub fn order(&self, language: Language) {
        let mut known = self.known();
        if !known.orders.contains(&language) {
            known.orders.push(language);
        }
        known.failed = None;
        drop(known);
        (self.changed)();
        self.wants.notify_one();
    }

    /// Keeps a file of the person's, and shows it. Why it cannot be is also said where languages are chosen.
    pub fn add(&self, bytes: &[u8]) -> Result<(), Sentence> {
        let added = self.known().kept.add(bytes).map_err(said);
        match added {
            Ok(language) => self.choose(Some(language)),
            Err(why) => self.refuse(why),
        }
    }

    /// The same with the file at `path`.
    pub fn add_file(&self, path: &Path) -> Result<(), Sentence> {
        let mut bytes = Vec::new();
        let read = std::fs::File::open(path).and_then(|file| {
            let most = MAX_FILE_BYTES as u64 + 1;
            file.take(most).read_to_end(&mut bytes)
        });
        match read {
            Ok(_) => self.add(&bytes),
            Err(why) => self.refuse(sentence!(
                "The file could not be read: {reason}",
                reason = why
            )),
        }
    }

    /// Nothing came of a file the person chose, and this is why.
    pub fn refuse(&self, why: Sentence) -> Result<(), Sentence> {
        self.known().failed = Some(why.clone());
        (self.changed)();
        Err(why)
    }

    /// Lets go of the file the person added, or else of the one that was fetched.
    pub fn remove(&self, language: Language) -> Result<(), Sentence> {
        let mut known = self.known();
        let held = known.kept.held().iter();
        let added = held.filter(|held| held.about.language == language);
        let added = added.into_iter().any(Held::added);
        known.kept.remove(language, added).map_err(said)?;
        self.turned(known);
        Ok(())
    }

    /// Where the person can offer a translation of their own.
    pub fn share() -> String {
        PUBLISHED.share(RELEASE)
    }

    /// Fetches what is wanted, for as long as this process has these languages.
    pub async fn follow(self: Arc<Self>, web: impl Web) {
        loop {
            let next = self.fetch(&web).await;
            tokio::select! {
                () = self.wants.notified() => {}
                () = wait(next) => {}
            }
        }
    }

    /// Fetches what is missing. Returns when to look again, if ever.
    async fn fetch(&self, web: &impl Web) -> Option<Duration> {
        let (asked, wanted, orders, offer_due) = {
            let mut known = self.known();
            let now = SystemTime::now();
            let orders = known.orders.clone();
            let looks = std::mem::take(&mut known.asked);
            let (asked, wanted) = (looks || !orders.is_empty(), self.wanted(&known));
            if !asked && wanted.is_english() {
                return None;
            }
            if let Some(until) = known.kept.waits(now) {
                if asked {
                    known.orders.clear();
                    known.failed = Some(sentence!(
                        "The languages can be asked for again in a while."
                    ));
                    drop(known);
                    (self.changed)();
                }
                return Some(until.duration_since(now).unwrap_or_default());
            }
            let age = known.kept.age(now);
            let due = looks || age.is_none_or(|age| age >= DAY);
            if !due && orders.is_empty() && known.kept.missing(wanted).is_none() {
                return Some(DAY.saturating_sub(age.unwrap_or_default()));
            }
            known.fetching = true;
            (asked, wanted, orders, due)
        };
        (self.changed)();
        let fetched = self.fetch_from(web, wanted, &orders, offer_due).await;
        let mut known = self.known();
        // Those that came, and those that did not: whoever still wants one asks again.
        known.orders.retain(|order| !orders.contains(order));
        known.fetching = false;
        let next = match fetched {
            Ok(()) => {
                known.failed = None;
                DAY
            }
            Err(NotFetched::Busy(wait)) => {
                let now = SystemTime::now();
                known.kept.wait(now + wait, now);
                known.failed = Some(sentence!(
                    "The languages can be asked for again in a while."
                ));
                wait
            }
            // Nobody asked for it: a version may have none, and English is shown all the same.
            Err(NotFetched::Missing) if !asked => DAY,
            Err(why) => {
                known.failed = Some(match why {
                    NotFetched::Missing => {
                        sentence!("No languages are published for this version yet.")
                    }
                    NotFetched::Failed(reason) => {
                        sentence!(
                            "The languages could not be fetched: {reason}",
                            reason = reason
                        )
                    }
                    _ => sentence!("What came is no language of this version."),
                });
                PAUSE
            }
        };
        self.read(&mut known);
        drop(known);
        (self.changed)();
        Some(next)
    }

    async fn fetch_from(
        &self,
        web: &impl Web,
        wanted: Language,
        orders: &[Language],
        offer_due: bool,
    ) -> Result<(), NotFetched> {
        let refused = |why: Refusal| match why {
            Refusal::Disk(_) => NotFetched::Failed(why.to_string()),
            _ => NotFetched::TooLarge,
        };
        if offer_due {
            let offer = web.get(&PUBLISHED.offer(RELEASE), MAX_OFFER_BYTES).await?;
            self.known().kept.take_offer(&offer).map_err(refused)?;
        }
        for wanted in orders.iter().copied().chain([wanted]) {
            let missing = self.known().kept.missing(wanted).map(|one| one.language);
            let Some(language) = missing else {
                continue;
            };
            let address = PUBLISHED.file(RELEASE, language);
            let file = web.get(&address, MAX_FILE_BYTES).await?;
            self.known().kept.take(language, &file).map_err(refused)?;
        }
        Ok(())
    }
}

async fn wait(next: Option<Duration>) {
    match next {
        Some(next) => tokio::time::sleep(next).await,
        None => std::future::pending().await,
    }
}

/// What the person reads when a file of theirs is refused.
fn said(why: Refusal) -> Sentence {
    match why {
        Refusal::Unreadable => sentence!("This is no language file."),
        Refusal::Nameless => sentence!("The file does not say which language it is."),
        Refusal::English => sentence!("English is part of Athena and needs no file."),
        Refusal::TooLarge => sentence!("The file is too large."),
        Refusal::Missing => sentence!("That language is not on this device."),
        why => sentence!(
            "The language could not be kept: {reason}",
            reason = why.to_string()
        ),
    }
}

impl Shown {
    /// The words of that file, out of the state folder `home`.
    pub fn words(&self, home: &Path) -> Words {
        let Some((language, release, _)) = &self.0 else {
            return Words::ENGLISH;
        };
        let kept = Kept::open(home.join(FOLDER), RELEASE);
        let is_it = |held: &&Held| held.about.language == *language && held.release == *release;
        let text = (kept.held().iter().find(is_it)).and_then(|held| kept.text(held).ok());
        text.and_then(|text| Words::read(&text).ok())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::BTreeMap,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
    };

    /// A web that has these files, and counts what it is asked for.
    #[derive(Default)]
    struct Shelf {
        files: Mutex<BTreeMap<String, Vec<u8>>>,
        busy: Mutex<Option<Duration>>,
        asked: AtomicUsize,
    }
    impl Web for &Shelf {
        async fn get(&self, address: &str, most: usize) -> Result<Vec<u8>, NotFetched> {
            self.asked.fetch_add(1, Relaxed);
            if let Some(wait) = *self.busy.lock().unwrap() {
                return Err(NotFetched::Busy(wait));
            }
            let files = self.files.lock().unwrap();
            let file = files.get(address).ok_or(NotFetched::Missing)?;
            assert!(file.len() <= most);
            Ok(file.clone())
        }
    }
    fn romanian(open: &str) -> Vec<u8> {
        format!(
            "msgid \"\"\nmsgstr \"\"\n\"Language: ro\\n\"\n\"X-Language-Name: Română\\n\"\n\
             \nmsgid \"Open\"\nmsgstr \"{open}\"\n"
        )
        .into_bytes()
    }
    impl Shelf {
        /// Publishes Romanian, as [`languages::collect`] writes it.
        fn publish(&self, open: &str) {
            let file = romanian(open);
            let about = languages::kept::describe(&file).unwrap();
            let offer = languages::kept::Offer {
                release: RELEASE.to_owned(),
                messages: 5,
                languages: vec![about.clone()],
            };
            let mut files = self.files.lock().unwrap();
            files.insert(PUBLISHED.file(RELEASE, about.language), file);
            let offer = serde_json::to_vec(&offer).unwrap();
            files.insert(PUBLISHED.offer(RELEASE), offer);
        }
        fn asked(&self) -> usize {
            self.asked.swap(0, Relaxed)
        }
    }
    fn language(tag: &str) -> Option<Language> {
        Some(Language::parse(tag).unwrap())
    }
    fn open(home: &Path, device: Option<Language>) -> Languages {
        let settings = Arc::new(Settings::open(home).unwrap());
        Languages::open(home, settings, device, || {})
    }
    fn says(words: Words) -> String {
        sentence!("Open").said_in(words).into_owned()
    }

    #[tokio::test]
    async fn the_language_of_the_device_is_fetched_once_and_shown_without_the_web_after_that() {
        let (home, web) = (tempfile::tempdir().unwrap(), Shelf::default());
        web.publish("Deschide");
        let here = open(home.path(), language("ro-md"));
        assert_eq!(says(here.words()), "Open");
        assert_eq!(here.fetch(&&web).await, Some(DAY));
        assert_eq!((says(here.words()).as_str(), web.asked()), ("Deschide", 2));
        assert!(here.fetch(&&web).await.unwrap() <= DAY);
        assert_eq!(web.asked(), 0);
        // Another process that has the folder reads the same file, and so does the next run.
        assert_eq!(says(here.shown().words(home.path())), "Deschide");
        assert_eq!(says(open(home.path(), language("ro")).words()), "Deschide");
    }

    #[tokio::test]
    async fn for_english_nobody_is_asked_until_the_person_looks() {
        let (home, web) = (tempfile::tempdir().unwrap(), Shelf::default());
        web.publish("Deschide");
        for device in [None, language("en-gb"), language("en")] {
            assert_eq!(open(home.path(), device).fetch(&&web).await, None);
        }
        let here = open(home.path(), language("ro"));
        here.choose(language("en")).unwrap();
        assert_eq!(here.fetch(&&web).await, None);
        assert_eq!(web.asked(), 0);
        here.look();
        assert_eq!(here.fetch(&&web).await, Some(DAY));
        // The list and nothing more.
        assert_eq!(web.asked(), 1);
        let state = here.state();
        assert_eq!(state.shown, Language::ENGLISH);
        let choice = &state.choices[0];
        assert_eq!((choice.about.name.as_str(), choice.here), ("Română", false));
        here.choose(language("ro")).unwrap();
        here.fetch(&&web).await;
        assert_eq!((says(here.words()).as_str(), web.asked()), ("Deschide", 1));
        here.choose(None).unwrap();
        assert_eq!(here.state().chosen, None);
        assert_eq!(says(here.words()), "Deschide");
    }

    #[tokio::test]
    async fn a_language_is_downloaded_without_being_written_in_and_let_go_of() {
        let (home, web) = (tempfile::tempdir().unwrap(), Shelf::default());
        web.publish("Deschide");
        let here = open(home.path(), language("en"));
        here.look();
        here.fetch(&&web).await;
        web.asked();
        let romanian = language("ro").unwrap();
        here.order(romanian);
        assert!(here.state().choices[0].coming);
        here.fetch(&&web).await;
        let choice = here.state().choices[0].clone();
        assert!(choice.here && !choice.coming && web.asked() == 1);
        assert_eq!(says(here.words()), "Open");
        here.remove(romanian).unwrap();
        assert!(!here.state().choices[0].here);
        assert_eq!(here.fetch(&&web).await, None, "and it does not come back");
        // One that cannot come is told of, and is not on its way for ever.
        *web.busy.lock().unwrap() = Some(Duration::from_secs(900));
        here.order(romanian);
        here.fetch(&&web).await;
        let state = here.state();
        assert!(state.failed.is_some() && !state.choices[0].coming);
        here.order(romanian);
        here.fetch(&&web).await;
        assert!(!here.state().choices[0].coming);
    }

    #[tokio::test]
    async fn a_better_translation_comes_when_it_is_looked_for_again() {
        let (home, web) = (tempfile::tempdir().unwrap(), Shelf::default());
        web.publish("Deschide");
        let here = open(home.path(), language("ro"));
        here.fetch(&&web).await;
        web.publish("Deschideți");
        web.asked();
        // What came a moment ago is not asked for again.
        here.look();
        assert!(here.fetch(&&web).await.unwrap() <= DAY);
        assert_eq!((says(here.words()).as_str(), web.asked()), ("Deschide", 0));
        here.known().asked = true;
        here.fetch(&&web).await;
        assert_eq!(
            (says(here.words()).as_str(), web.asked()),
            ("Deschideți", 2)
        );
    }

    #[tokio::test]
    async fn a_file_of_the_persons_goes_first_until_it_is_removed() {
        let (home, web) = (tempfile::tempdir().unwrap(), Shelf::default());
        web.publish("Deschide");
        let here = open(home.path(), language("ro"));
        here.fetch(&&web).await;
        here.add(&romanian("Fă-te sesam")).unwrap();
        assert_eq!(says(here.words()), "Fă-te sesam");
        let state = here.state();
        assert!(state.choices.len() == 1 && state.choices[0].added);
        here.remove(language("ro").unwrap()).unwrap();
        assert_eq!(says(here.words()), "Deschide");
        let file = home.path().join("mine.po");
        std::fs::write(&file, "no such thing").unwrap();
        let why = here.add_file(&file).unwrap_err();
        assert_eq!(why, sentence!("This is no language file."));
        assert_eq!(here.state().failed, Some(why));
        std::fs::write(&file, romanian("Altfel")).unwrap();
        here.add_file(&file).unwrap();
        assert_eq!(says(here.words()), "Altfel");
        assert_eq!(here.state().failed, None);
    }

    #[tokio::test]
    async fn a_server_that_says_later_is_left_alone_and_what_is_wrong_is_said_to_who_asked() {
        let (home, web) = (tempfile::tempdir().unwrap(), Shelf::default());
        let here = open(home.path(), language("ro"));
        // A version without languages is no trouble of anybody who did not ask.
        assert_eq!(here.fetch(&&web).await, Some(DAY));
        assert_eq!(here.state().failed, None);
        here.look();
        assert_eq!(here.fetch(&&web).await, Some(PAUSE));
        let none = sentence!("No languages are published for this version yet.");
        assert_eq!(here.state().failed, Some(none));
        *web.busy.lock().unwrap() = Some(Duration::from_secs(900));
        here.look();
        here.fetch(&&web).await;
        web.asked();
        here.look();
        assert!(here.fetch(&&web).await.unwrap() <= Duration::from_secs(900));
        assert_eq!(web.asked(), 0);
        assert!(here.state().failed.is_some() && !here.state().fetching);
    }
}
