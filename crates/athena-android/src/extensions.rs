//! What an extension needs of a phone: a process Android isolates, the devices this phone reaches and itself, and the person's
//! files, by the system's own choosers.
use crate::{
    java::Activity,
    phones::{PhoneDesk, runtime},
};
use athena_api::{Sentence, Words, sentence};
use athena_app::{
    extensions::{
        Extensions,
        page::{Hands, Process, Stop},
    },
    languages::Languages,
    owner::Owner,
    program::{self, Ran},
};
use athena_plugin_api::{Kind, file::MOST_FILE};
use athena_view::extensions::{Chosen, Place, Unsaved};
use std::{
    io::{self, BufReader},
    net::Shutdown,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

pub(crate) type Shelf = athena_view::extensions::Shelf<Phone>;

pub(crate) struct Phone {
    owner: Arc<Owner>,
    languages: Arc<Languages>,
    activity: Arc<Activity>,
    /// None when the list of other devices could not be opened.
    desk: Option<Arc<PhoneDesk>>,
    /// What the next page's process is called.
    next: AtomicI64,
}

pub(crate) fn shelf(
    owner: &Arc<Owner>,
    languages: &Arc<Languages>,
    activity: &Arc<Activity>,
    desk: Option<&Arc<PhoneDesk>>,
) -> Shelf {
    let phone = Phone {
        owner: owner.clone(),
        languages: languages.clone(),
        activity: activity.clone(),
        desk: desk.cloned(),
        next: AtomicI64::new(1),
    };
    Shelf::new(Extensions::open(owner.home()), Arc::new(phone))
}

/// Runs a program on this phone through its own `adbd`, with the shell's rights and not this app's few.
async fn here(owner: &Owner, words: &[String], stop: Stop) -> Result<Ran, Sentence> {
    let (address, key) = owner.own_adb().await.ok_or(sentence!(
        "For this phone itself Athena needs Wireless debugging on and paired once: Connect, Privileged service."
    ))?;
    let (near, far) = tokio::io::duplex(256 * 1024);
    tokio::select! {
        biased;
        ran = program::on_phone(near, words, stop.stopped()) => ran,
        ended = athena_adb::speak_for(far, address, key) => Err(match ended {
            Ok(()) => sentence!("this phone's ADB closed the connection"),
            Err(error) => Sentence::quoted(error),
        }),
    }
}

impl Hands for Phone {
    fn start(&self) -> io::Result<Process> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let line = self
            .activity
            .start_extension(id)
            .map_err(io::Error::other)?;
        let (from, end) = (line.try_clone()?, line.try_clone()?);
        let activity = self.activity.clone();
        Ok(Process {
            from: Box::new(BufReader::new(from)),
            to: Box::new(line),
            end: Box::new(move || {
                let _ = end.shutdown(Shutdown::Both);
                activity.end_extension(id);
            }),
        })
    }

    fn run(&self, device: Option<&str>, words: Vec<String>, stop: Stop) -> Result<Ran, Sentence> {
        runtime().block_on(async {
            match (device, &self.desk) {
                (None, _) => here(&self.owner, &words, stop).await,
                (Some(key), Some(desk)) => desk.desk().program(key, words, stop.stopped()).await,
                (Some(_), None) => Err(sentence!("The list of your devices could not be opened.")),
            }
        })
    }

    fn words(&self) -> Words {
        self.languages.words()
    }

    fn changed(&self) {
        self.owner.permissions().touch();
    }
}

impl Place for Phone {
    const HERE: Kind = Kind::Phone;

    fn known(&self, key: &str) -> Option<(Kind, String)> {
        let devices = self.desk.as_ref()?.desk().phones().into_iter();
        let device = devices
            .map(|device| device.phone)
            .find(|device| device.key == key)?;
        let kind = match device.is_computer() {
            true => Kind::Computer,
            false => Kind::Phone,
        };
        Some((kind, device.name))
    }

    fn choose(&self, then: Chosen) {
        let (reply, chosen) = tokio::sync::oneshot::channel();
        let title = sentence!("Choose an extension");
        let title = title.said_in(self.words()).into_owned();
        if let Err(why) = self.activity.pick_file(reply, MOST_FILE, &title) {
            return then(Err(why));
        }
        runtime().spawn(async move {
            match chosen.await {
                Ok(Ok(Some(file))) => then(Ok(file)),
                Ok(Err(why)) => then(Err(why)),
                _ => {}
            }
        });
    }

    fn save(&self, name: &str, file: Vec<u8>, otherwise: Unsaved) {
        if let Err(why) = self.activity.save_file(name, &file, otherwise) {
            log::warn!("save: {why}");
        }
    }
}
