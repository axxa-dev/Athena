//! Newer releases of Athena: looks once a day whether there is one, and puts it in place when its person wants that.
//!
//! What a release is called and what proves it is `axxa-updates`. Here is when it is asked for, and how it takes the place
//! of this one: on a computer in the folder Athena runs from, on a phone through Android, which asks its person.
//!
//! An Athena that somebody built by hand is no release, so nothing is newer than it and nothing is asked. Neither is it
//! where somebody else brings the next one.
use crate::settings::Settings;
pub use ::updates::Build;
use ::updates::{
    Artifact, Channel, Digest, Follow, Found, Kind, LIST, MOST_LISTED, Publisher, SIGNATURE,
    Signed, listing, newest,
};
use athena_api::{Sentence, sentence};
use athena_net::web::{NotFetched, Web};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

const REPOSITORY: &str = "axxa-dev/Athena";
/// Who makes the releases. While a channel has no key here, its releases are only told of, and fetched by hand.
const PUBLISHER: Publisher = Publisher {
    product: "athena",
    keys: &[(
        Channel::Dev,
        [
            19, 188, 68, 214, 111, 36, 112, 227, 19, 0, 76, 152, 182, 50, 98, 52, 255, 233, 230,
            241, 211, 9, 156, 101, 225, 46, 188, 138, 112, 77, 39, 78,
        ],
    )],
};
/// What the person chose, among the settings.
const DAILY: &str = "updates.daily";
const EARLY: &str = "updates.early";
const ALONE: &str = "updates.alone";
/// Beside the settings: written when it was looked for, with the name of what was there.
const LOOKED: &str = "updates.looked";

const DAY: Duration = Duration::from_secs(24 * 3600);
/// Until it is tried again after it failed.
const PAUSE: Duration = Duration::from_secs(3600);
/// After a start there is more urgent work.
const SOON: Duration = Duration::from_secs(60);
const MOST_ANSWERED: usize = 4 * 1024 * 1024;
const MOST_FETCHED: u64 = 256 * 1024 * 1024;

/// The release this Athena is: `dev.42` was said in `ATHENA_RELEASE` when it was built. None for one built by hand.
pub fn running() -> Option<Build> {
    Build::of(env!("CARGO_PKG_VERSION"), option_env!("ATHENA_RELEASE"))
}

/// Gives the system the package at this path.
pub type Give = Box<dyn Fn(&Path) -> Result<(), Sentence> + Send + Sync>;

/// What this Athena is called: `0.1.0-dev.42`, or only `0.1.0` where somebody built it by hand.
pub fn version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let by_hand = || env!("CARGO_PKG_VERSION").to_owned();
        running().map_or_else(by_hand, |build| build.to_string())
    });
    &VERSION
}

/// How a release takes the place of this one.
pub enum Place {
    /// In the folder it runs from.
    #[cfg(feature = "desktop")]
    Programs(::updates::Programs),
    /// By the system, which is given the file and asks its person.
    Package(Give),
    /// Its person has to do it, for this reason.
    ByHand(Sentence),
    /// Somebody else brings it, and nothing is asked here.
    Elsewhere(Sentence),
}

#[cfg(feature = "desktop")]
impl Place {
    /// That of the programs of a computer: the folder of the one that asks. To be called when it starts, as its name is of
    /// a file that is gone after an update.
    pub fn of_this_computer() -> Self {
        use ::updates::{Kept, Programs};
        if crate::paths::from_the_store() {
            return Self::Elsewhere(sentence!(
                "The Microsoft Store keeps this Athena up to date."
            ));
        }
        let programs = std::env::current_exe().and_then(|own| Programs::beside(&own));
        let programs = match programs {
            Ok(programs) => programs,
            Err(why) => return Self::ByHand(Sentence::quoted(why)),
        };
        match programs.kept_by() {
            None => {
                programs.tidy(PUBLISHER.product);
                Self::Programs(programs)
            }
            Some(Kept::Flatpak) => {
                Self::Elsewhere(sentence!("Flatpak keeps this Athena up to date."))
            }
            Some(Kept::AppImage) => Self::ByHand(sentence!("An AppImage does not replace itself.")),
            Some(Kept::System) => Self::ByHand(sentence!(
                "Athena is in a folder of the system, where only that replaces it."
            )),
        }
    }
}

/// How it stands with a newer release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// Nothing is looked for here, and why.
    Elsewhere(Sentence),
    /// None is known.
    #[default]
    None,
    Looking,
    /// This one is there. With a reason it cannot be put in place from here.
    There {
        build: Build,
        page: String,
        by_hand: Option<Sentence>,
    },
    /// So much of it is here, of a hundred.
    Coming(Build, u8),
    /// The system has it, and asks its person.
    Given(Build),
    /// It is in place, and runs from the next start.
    InPlace(Build),
    Failed(Sentence),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// What runs: `0.1.0-dev.42`, or only the version of one that was built by hand.
    pub running: String,
    pub daily: bool,
    pub early: bool,
    /// Put in place without asking. None where the system asks anyway, or its person does it.
    pub alone: Option<bool>,
    pub stage: Stage,
}

pub struct Updates {
    settings: Arc<Settings>,
    home: PathBuf,
    running: Option<Build>,
    place: Place,
    publisher: Publisher,
    known: Mutex<Known>,
    wants: Notify,
    changed: Box<dyn Fn() + Send + Sync>,
}
#[derive(Default)]
struct Known {
    stage: Stage,
    asked: Option<Asked>,
    /// What can be put in place.
    offered: Option<(Found, Artifact)>,
}
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Look,
    Install,
}

impl Updates {
    /// Those of the Athena whose state is in `home`. `changed` is called whenever [`Updates::state`] is different.
    pub fn open(
        home: &Path,
        settings: Arc<Settings>,
        place: Place,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::of(running(), PUBLISHER, home, settings, place, changed)
    }
    fn of(
        running: Option<Build>,
        publisher: Publisher,
        home: &Path,
        settings: Arc<Settings>,
        place: Place,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let stage = match (&place, running) {
            (Place::Elsewhere(why), _) => Stage::Elsewhere(why.clone()),
            (_, None) => Stage::Elsewhere(sentence!(
                "This Athena was built by hand, and is not updated from here."
            )),
            _ => Stage::None,
        };
        Self {
            settings,
            home: home.to_owned(),
            running,
            place,
            publisher,
            known: Mutex::new(Known {
                stage,
                ..Default::default()
            }),
            wants: Notify::new(),
            changed: Box::new(changed),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn stands(&self, stage: Stage) {
        self.known().stage = stage;
        (self.changed)();
    }
    fn follows(&self) -> Follow {
        let own = self
            .running
            .map_or(Follow::Stable, |build| Follow::of(build.channel));
        match self.settings.flag(EARLY, own == Follow::Early) {
            true => Follow::Early,
            false => Follow::Stable,
        }
    }
    fn replaces_itself(&self) -> bool {
        #[cfg(feature = "desktop")]
        return matches!(self.place, Place::Programs(_));
        #[cfg(not(feature = "desktop"))]
        false
    }
    fn daily(&self) -> bool {
        self.settings.flag(DAILY, true)
    }
    fn alone(&self) -> bool {
        self.replaces_itself() && self.settings.flag(ALONE, false)
    }

    pub fn state(&self) -> State {
        let version = || env!("CARGO_PKG_VERSION").to_owned();
        State {
            running: self.running.map_or_else(version, |build| build.to_string()),
            daily: self.daily(),
            early: self.follows() == Follow::Early,
            alone: self.replaces_itself().then(|| self.alone()),
            stage: self.known().stage.clone(),
        }
    }

    pub fn set_daily(&self, on: bool) -> Result<(), Sentence> {
        self.settings.set_flag(DAILY, on)?;
        self.wants.notify_one();
        (self.changed)();
        Ok(())
    }
    /// What is there for one who follows other releases is another one, so it is looked for again.
    pub fn set_early(&self, on: bool) -> Result<(), Sentence> {
        self.settings.set_flag(EARLY, on)?;
        self.look();
        Ok(())
    }
    pub fn set_alone(&self, on: bool) -> Result<(), Sentence> {
        self.settings.set_flag(ALONE, on)?;
        if on {
            self.install();
        }
        (self.changed)();
        Ok(())
    }
    /// The person wants to know whether there is a newer one.
    pub fn look(&self) {
        self.ask(Asked::Look);
    }
    /// The person wants the one that is there.
    pub fn install(&self) {
        if self.known().offered.is_some() {
            self.ask(Asked::Install);
        }
    }
    fn ask(&self, what: Asked) {
        self.known().asked = Some(what);
        self.wants.notify_one();
    }
    /// The system did not install what it was given: for this reason, or because its person did not want it now.
    pub fn refused(&self, why: Option<Sentence>) {
        let offered = self.known().offered.clone();
        self.stands(match (why, offered) {
            (Some(why), _) => Stage::Failed(why),
            (None, Some((found, _))) => Stage::There {
                build: found.build,
                page: found.page(),
                by_hand: None,
            },
            (None, None) => Stage::None,
        });
    }

    /// Looks for a newer one as long as this runs.
    pub async fn follow(self: Arc<Self>, web: impl Web) {
        let mut next = Some(SOON);
        while !matches!(self.known().stage, Stage::Elsewhere(_)) {
            tokio::select! {
                () = self.wants.notified() => {}
                () = wait(next) => {}
            }
            next = self.turn(&web).await;
        }
    }
    /// Does what is asked for, or what a day brings. Returns when there is something to do again, if ever.
    async fn turn(&self, web: &impl Web) -> Option<Duration> {
        let asked = self.known().asked.take();
        let done = match asked {
            Some(Asked::Install) => self.fetch(web).await,
            None if !self.daily() || self.rests() > Duration::ZERO => Ok(()),
            _ => match self.look_at(web).await {
                Ok(()) if self.alone() => self.fetch(web).await,
                done => done,
            },
        };
        let failed = done.is_err();
        if let Err(why) = done {
            self.stands(Stage::Failed(why));
        }
        let next = if failed { PAUSE } else { self.rests() };
        self.daily().then_some(next)
    }
    /// How long it is not looked again. What was there last time is looked for at once, as nobody took it.
    fn rests(&self) -> Duration {
        let looked = self.home.join(LOOKED);
        let was_there = || Build::parse(fs::read_to_string(&looked).ok()?.trim());
        let waits = matches!(self.known().stage, Stage::None);
        if waits && was_there().is_some_and(|build| self.running.is_none_or(|own| own != build)) {
            return Duration::ZERO;
        }
        let at = fs::metadata(&looked).and_then(|about| about.modified());
        let age = at.ok().and_then(|at| at.elapsed().ok());
        DAY.saturating_sub(age.unwrap_or(DAY))
    }

    /// Looks for a newer one now.
    pub async fn look_at(&self, web: &impl Web) -> Result<(), Sentence> {
        let Some(running) = self.running else {
            return Ok(());
        };
        self.stands(Stage::Looking);
        self.known().offered = None;
        let answer = web.get(&listing(REPOSITORY), MOST_ANSWERED).await;
        let answer = answer.map_err(not_fetched)?;
        let found = newest(REPOSITORY, &answer, self.follows(), running)
            .map_err(|_| sentence!("What came is no list of releases."))?;
        let name = found.as_ref().map(|found| found.build.to_string());
        let kept = fs::write(self.home.join(LOOKED), name.unwrap_or_default());
        kept.map_err(|why| sentence!("It could not be kept: {reason}", reason = why))?;
        let Some(found) = found else {
            self.stands(Stage::None);
            return Ok(());
        };
        let (build, page) = (found.build, found.page());
        let by_hand = match self.file_of(web, &found).await? {
            Ok(artifact) => {
                self.known().offered = Some((found, artifact));
                None
            }
            Err(why) => Some(why),
        };
        self.stands(Stage::There {
            build,
            page,
            by_hand,
        });
        Ok(())
    }
    /// The file of `found` that is for this device, or why there is none that can be put in place from here.
    async fn file_of(
        &self,
        web: &impl Web,
        found: &Found,
    ) -> Result<Result<Artifact, Sentence>, Sentence> {
        if let Place::ByHand(why) = &self.place {
            return Ok(Err(why.clone()));
        }
        if !found.signed || !self.publisher.has_key(found.build.channel) {
            return Ok(Err(sentence!(
                "Its files are not signed yet, so Athena does not take them by itself."
            )));
        }
        let list = web.get(&found.address(LIST), MOST_LISTED).await;
        let signature = web.get(&found.address(SIGNATURE), 64).await;
        let signed = Signed {
            list: list.map_err(not_fetched)?,
            signature: signature.map_err(not_fetched)?,
        };
        let release = self.publisher.open(&signed).ok();
        let release = release
            .filter(|release| release.build == found.build)
            .ok_or(sentence!(
                "The new release is not signed by whoever makes Athena. It was not taken."
            ))?;
        let kind = match self.place {
            Place::Package(_) => Kind::Package,
            _ => Kind::Archive,
        };
        let system = (std::env::consts::OS, std::env::consts::ARCH);
        let artifact = release.artifact(system.0, system.1, kind);
        let none = || sentence!("It has no file for this system.");
        Ok(artifact.cloned().ok_or_else(none))
    }

    /// Fetches what is offered, and puts it in place if it is what was signed.
    pub async fn fetch(&self, web: &impl Web) -> Result<(), Sentence> {
        let Some((found, artifact)) = self.known().offered.clone() else {
            return Ok(());
        };
        let build = found.build;
        self.stands(Stage::Coming(build, 0));
        let not_kept = |why: io::Error| sentence!("It could not be kept: {reason}", reason = why);
        let file = tempfile::NamedTempFile::new_in(&self.home).map_err(not_kept)?;
        let mut comes = Comes {
            file: file.as_file(),
            digest: Digest::default(),
        };
        let percent = AtomicU8::new(0);
        let came = |here: u64, all: Option<u64>| {
            let all = all.unwrap_or(MOST_FETCHED).max(1);
            let now = (here.min(all) * 100 / all) as u8;
            if percent.swap(now, Ordering::Relaxed) != now {
                self.stands(Stage::Coming(build, now));
            }
        };
        let address = found.address(&artifact.file);
        let fetched = web.save(&address, MOST_FETCHED, &mut comes, &came).await;
        fetched.map_err(not_fetched)?;
        if comes.digest.hash() != artifact.hash {
            return Err(sentence!(
                "What came is not what was published. It was not taken."
            ));
        }
        file.as_file().sync_all().map_err(not_kept)?;
        let stage = self.put(file.path(), &artifact, build)?;
        if matches!(stage, Stage::InPlace(_)) {
            self.known().offered = None;
        }
        self.stands(stage);
        Ok(())
    }
    fn put(&self, file: &Path, artifact: &Artifact, build: Build) -> Result<Stage, Sentence> {
        let _ = artifact;
        match &self.place {
            #[cfg(feature = "desktop")]
            Place::Programs(programs) => {
                use ::updates::NotReplaced;
                let archive = fs::File::open(file).map_err(Sentence::quoted)?;
                let replaced = tokio::task::block_in_place(|| programs.replace(archive, artifact));
                replaced.map_err(|why| match why {
                    NotReplaced::Another => {
                        sentence!("What came is not what was published. It was not taken.")
                    }
                    NotReplaced::NotWritten(why) => sentence!(
                        "The new programs could not be put in place: {reason}",
                        reason = why
                    ),
                    NotReplaced::Mixed(why) => sentence!(
                        "Only some of the programs are new. Install Athena again: {reason}",
                        reason = why
                    ),
                })?;
                Ok(Stage::InPlace(build))
            }
            Place::Package(give) => give(file).map(|()| Stage::Given(build)),
            Place::ByHand(why) | Place::Elsewhere(why) => Err(why.clone()),
        }
    }
}

/// A file that comes, and is reckoned on the way.
struct Comes<'a> {
    file: &'a fs::File,
    digest: Digest,
}
impl Write for Comes<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.file.write(bytes)?;
        self.digest.write_all(&bytes[..written])?;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

async fn wait(next: Option<Duration>) {
    match next {
        Some(next) => tokio::time::sleep(next).await,
        None => std::future::pending().await,
    }
}
fn not_fetched(why: NotFetched) -> Sentence {
    match why {
        NotFetched::Busy(_) => sentence!("GitHub does not want to be asked for a while."),
        NotFetched::Missing => sentence!("The release is not there any more."),
        NotFetched::TooLarge => sentence!("What came is larger than a release can be."),
        NotFetched::Failed(reason) => {
            sentence!("It could not be fetched: {reason}", reason = reason)
        }
    }
}

#[cfg(all(test, feature = "desktop", unix))]
mod tests {
    use super::*;
    use ::updates::{
        Programs,
        publish::{Built, archive, public_key, publish},
    };
    use std::collections::HashMap;

    const SECRET: [u8; 32] = [5; 32];

    /// What GitHub would say of a repository with these releases.
    #[derive(Default)]
    struct Hub {
        files: Mutex<HashMap<String, Vec<u8>>>,
        asked: Mutex<Vec<String>>,
    }
    impl Hub {
        fn put(&self, address: String, file: Vec<u8>) {
            self.files.lock().unwrap().insert(address, file);
        }
        fn asked(&self) -> usize {
            std::mem::take(&mut *self.asked.lock().unwrap()).len()
        }
    }
    impl Web for &Hub {
        async fn get(&self, address: &str, most: usize) -> Result<Vec<u8>, NotFetched> {
            self.asked.lock().unwrap().push(address.to_owned());
            let file = self.files.lock().unwrap().get(address).cloned();
            let file = file.ok_or(NotFetched::Missing)?;
            (file.len() <= most)
                .then_some(file)
                .ok_or(NotFetched::TooLarge)
        }
        async fn save(
            &self,
            address: &str,
            most: u64,
            to: &mut (impl Write + Send),
            came: &(dyn Fn(u64, Option<u64>) + Sync),
        ) -> Result<(), NotFetched> {
            let file = self.get(address, most as usize).await?;
            let half = file.len() / 2;
            to.write_all(&file[..half]).unwrap();
            came(half as u64, Some(file.len() as u64));
            to.write_all(&file[half..]).unwrap();
            came(file.len() as u64, Some(file.len() as u64));
            Ok(())
        }
    }

    /// A computer with an installed Athena, and the releases there are.
    struct Trial {
        home: tempfile::TempDir,
        hub: Hub,
        told: Arc<Mutex<Vec<Stage>>>,
    }
    const RUNS: &str = "0.1.0-dev.42";
    const NEWER: &str = "0.2.0-dev.43";
    impl Trial {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            fs::create_dir(home.path().join("bin")).unwrap();
            let trial = Self {
                home,
                hub: Hub::default(),
                told: Default::default(),
            };
            fs::write(trial.program(), "old").unwrap();
            trial
        }
        fn program(&self) -> PathBuf {
            self.home.path().join("bin/athena")
        }
        /// Publishes one, whose files are what `change` makes of them.
        fn publish(&self, build: &str, change: impl Fn(&str, Vec<u8>) -> Vec<u8>) {
            let build = Build::parse(build).unwrap();
            let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
            let file = build.file("athena", system, processor, Kind::Archive);
            let folder = file.strip_suffix(".tar.gz").unwrap();
            let out = self.home.path().join("out");
            let built = self.home.path().join("built.tar.gz");
            let packed = archive(folder, [("athena", b"new".as_slice(), true)]).unwrap();
            fs::write(&built, packed).unwrap();
            let built = Built {
                system: system.to_owned(),
                processor: processor.to_owned(),
                path: built,
            };
            publish("athena", build, Some(&SECRET), &[built], &out).unwrap();
            let at = format!(
                "https://github.com/{REPOSITORY}/releases/download/{}/",
                build.tag()
            );
            for name in [LIST, SIGNATURE, &file] {
                let bytes = fs::read(out.join(name)).unwrap();
                self.hub.put(format!("{at}{name}"), change(name, bytes));
            }
            let answer = format!(
                r#"[{{"tag_name": "{}", "draft": false, "assets": [{{"name": "{LIST}"}}, {{"name": "{SIGNATURE}"}}]}}]"#,
                build.tag()
            );
            self.hub.put(listing(REPOSITORY), answer.into_bytes());
        }
        fn open_with(&self, keys: &'static [(Channel, [u8; 32])], runs: Option<&str>) -> Updates {
            let programs = Programs::beside(&self.program()).unwrap();
            let settings = Arc::new(Settings::open(self.home.path()).unwrap());
            let told = self.told.clone();
            let publisher = Publisher {
                product: "athena",
                keys,
            };
            let runs = runs.and_then(Build::parse);
            let place = Place::Programs(programs);
            let mut updates =
                Updates::of(runs, publisher, self.home.path(), settings, place, || {});
            // What is told, in order, for the test to look at.
            updates.changed = Box::new(move || told.lock().unwrap().push(Stage::None));
            updates
        }
        fn open(&self) -> Updates {
            let keys = vec![(Channel::Dev, public_key(&SECRET))].leak();
            self.open_with(keys, Some(RUNS))
        }
        fn installed(&self) -> String {
            fs::read_to_string(self.program()).unwrap()
        }
    }
    fn there(updates: &Updates) -> Option<Option<Sentence>> {
        match updates.state().stage {
            Stage::There { build, by_hand, .. } => {
                assert_eq!(build.to_string(), NEWER);
                Some(by_hand)
            }
            _ => None,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_newer_one_is_told_of_and_takes_its_place_when_it_is_wanted() {
        let trial = Trial::new();
        trial.publish(NEWER, |_, bytes| bytes);
        let updates = trial.open();
        updates.install();
        let next = updates.turn(&&trial.hub).await.unwrap();
        assert!(next > Duration::from_secs(23 * 3600), "in a day: {next:?}");
        assert_eq!(
            there(&updates),
            Some(None),
            "it can be put in place from here"
        );
        assert_eq!(trial.installed(), "old", "nobody asked for it");
        // Nothing is asked again before a day is over.
        assert_eq!(trial.hub.asked(), 3);
        updates.turn(&&trial.hub).await;
        assert_eq!(trial.hub.asked(), 0);
        trial.told.lock().unwrap().clear();
        updates.install();
        updates.turn(&&trial.hub).await;
        assert_eq!(trial.installed(), "new");
        assert_eq!(
            updates.state().stage,
            Stage::InPlace(Build::parse(NEWER).unwrap())
        );
        assert!(
            trial.told.lock().unwrap().len() >= 4,
            "the window hears how far it is"
        );
        let left: Vec<_> = fs::read_dir(trial.home.path()).unwrap().flatten().collect();
        assert_eq!(left.len(), 4, "only what was there: {left:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_was_not_signed_or_was_changed_on_the_way_is_not_taken() {
        let trial = Trial::new();
        trial.publish(NEWER, |name, mut bytes| {
            if name.ends_with(".tar.gz") {
                bytes[20] ^= 1;
            }
            bytes
        });
        let updates = trial.open();
        updates.turn(&&trial.hub).await;
        updates.install();
        assert_eq!(updates.turn(&&trial.hub).await, Some(PAUSE));
        assert!(matches!(updates.state().stage, Stage::Failed(_)));
        assert_eq!(trial.installed(), "old");
        trial.publish(NEWER, |name, mut bytes| {
            if name == LIST {
                bytes[3] = if bytes[3] == b'0' { b'1' } else { b'0' };
            }
            bytes
        });
        updates.look();
        updates.turn(&&trial.hub).await;
        let Stage::Failed(why) = updates.state().stage else {
            panic!("{:?}", updates.state());
        };
        assert!(why.to_string().contains("not signed"), "{why}");
        updates.install();
        updates.turn(&&trial.hub).await;
        assert_eq!(trial.installed(), "old");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_that_nobody_can_vouch_for_is_told_of_with_its_page() {
        let trial = Trial::new();
        trial.publish(NEWER, |_, bytes| bytes);
        let updates = trial.open_with(&[], Some(RUNS));
        updates.turn(&&trial.hub).await;
        let Stage::There { page, by_hand, .. } = updates.state().stage else {
            panic!("{:?}", updates.state());
        };
        assert!(page.ends_with("/releases/tag/v0.2.0-dev.43"));
        assert!(by_hand.is_some());
        assert_eq!(trial.hub.asked(), 1, "nothing of it was fetched");
        updates.install();
        updates.turn(&&trial.hub).await;
        assert_eq!(trial.installed(), "old");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn its_person_decides_whether_it_looks_what_it_takes_and_whether_it_asks() {
        let trial = Trial::new();
        trial.publish(NEWER, |_, bytes| bytes);
        let updates = trial.open();
        assert!(updates.state().early, "one of its own kind");
        updates.set_daily(false).unwrap();
        assert_eq!(updates.turn(&&trial.hub).await, None);
        assert_eq!(trial.hub.asked(), 0);
        updates.set_early(false).unwrap();
        updates.turn(&&trial.hub).await;
        assert_eq!(
            updates.state().stage,
            Stage::None,
            "it is not for everybody"
        );
        updates.set_early(true).unwrap();
        updates.turn(&&trial.hub).await;
        assert_eq!(there(&updates), Some(None));
        // What is there is taken at once, and the next one when it is found.
        updates.set_alone(true).unwrap();
        updates.turn(&&trial.hub).await;
        assert_eq!(trial.installed(), "new");
        fs::write(trial.program(), "old").unwrap();
        updates.look();
        updates.turn(&&trial.hub).await;
        assert_eq!(trial.installed(), "new");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_was_there_is_looked_for_again_after_a_start() {
        let trial = Trial::new();
        trial.publish(NEWER, |_, bytes| bytes);
        trial.open().turn(&&trial.hub).await;
        let again = trial.open();
        assert_eq!(again.rests(), Duration::ZERO);
        again.turn(&&trial.hub).await;
        assert_eq!(there(&again), Some(None));
        // Once it runs, a day passes as any other.
        let keys = vec![(Channel::Dev, public_key(&SECRET))].leak();
        let new = trial.open_with(keys, Some(NEWER));
        assert!(new.rests() > Duration::from_secs(23 * 3600));
        assert_eq!(new.state().stage, Stage::None);
    }

    #[tokio::test]
    async fn one_that_was_built_by_hand_asks_nobody() {
        let trial = Trial::new();
        let updates = Arc::new(trial.open_with(&[], None));
        assert!(matches!(updates.state().stage, Stage::Elsewhere(_)));
        assert_eq!(updates.state().running, env!("CARGO_PKG_VERSION"));
        let hub: &'static Hub = Box::leak(Box::default());
        updates.look();
        tokio::time::timeout(Duration::from_secs(5), updates.follow(hub))
            .await
            .expect("it ends");
        assert_eq!(hub.asked(), 0);
    }
}
