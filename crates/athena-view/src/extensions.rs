//! The extensions as the interface shows them, over those that are kept and run (`athena_app::extensions`). A computer and a
//! phone differ only in their [`Place`]: how a process is started, a file chosen and one saved.
use athena_api::{Sentence, Speech, Words, sentence};
use athena_app::extensions::{
    Deed, End, Extensions as Kept, Installed, List, Offer, Whose as Of,
    page::{Hands, On, Open},
};
use athena_plugin_api::{
    Call, Kind,
    file::{Extension as File, PICTURE_SIDE},
    manifest::{Grant, Licence, Notice, Right},
    screen::{Piece, Shown},
};
use athena_ui::{
    Face,
    extensions::{
        Extension, ExtensionDeed, ExtensionList, ExtensionPage, ExtensionRight, Extensions,
        Offered, OpenedFor, OpenedPage, Whose,
    },
};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::SystemTime,
};

/// Given what is in the file the person chose, or why it could not be read. Not called when they chose none.
pub type Chosen = Box<dyn FnOnce(Result<Vec<u8>, Sentence>) + Send>;
/// Given why a file was not saved.
pub type Unsaved = Box<dyn FnOnce(Sentence) + Send>;

/// What differs between a computer and a phone.
pub trait Place: Hands {
    /// The device this runs on.
    const HERE: Kind;
    /// What the device with this key is and what it is called, if it is known.
    fn known(&self, key: &str) -> Option<(Kind, String)>;
    /// Has the person choose the file of an extension.
    fn choose(&self, then: Chosen);
    /// Saves a file where the person says.
    fn save(&self, name: &str, file: Vec<u8>, otherwise: Unsaved);
}

/// The extensions of this device, for its interface.
pub struct Shelf<P> {
    kept: Arc<Kept>,
    place: Arc<P>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    offered: Option<Result<Offer, Sentence>>,
    opened: Option<Opened>,
    /// The list as it was said last, and what it was said from.
    said: Option<(Arc<List>, Words, Arc<ExtensionList>)>,
    did: Option<Did>,
}

/// What they did, and how the file it is in was when it was read.
struct Did {
    read: Option<(u64, SystemTime)>,
    deeds: Arc<Vec<Deed>>,
}

struct Opened {
    open: Open,
    installed: Arc<Installed>,
    page: String,
    title: String,
    on: OpenedFor,
    trouble: Option<Sentence>,
    /// The screen as it was said last, and what it was said from.
    said: Option<(Arc<Shown>, Words, Arc<Shown>)>,
}

fn held(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// The key of a device a page can be opened for. None of the one this runs on.
fn key(on: &OpenedFor) -> Result<Option<&str>, Sentence> {
    match on {
        OpenedFor::Nothing => Err(sentence!("This page is for no device.")),
        OpenedFor::Here => Ok(None),
        OpenedFor::Device(key) => Ok(Some(key)),
    }
}

/// What an extension says of itself, in the language of `words`, and what one that is `installed` may do.
fn extension(
    file: &File,
    digest: &str,
    words: Words,
    installed: Option<&Installed>,
) -> Arc<Extension> {
    let words = file.words(words);
    let say = |text: &str| words.find(text).unwrap_or(text).to_owned();
    let manifest = &file.manifest;
    let pages = manifest.pages.iter().map(|page| ExtensionPage {
        id: page.id.clone(),
        title: say(&page.title),
        kinds: page.kinds.clone(),
    });
    let given = |right: &str| {
        let devices = installed.into_iter().flat_map(Installed::devices);
        let given = devices.filter_map(|key| {
            let on = key.map_or(OpenedFor::Here, |key| OpenedFor::Device(key.to_owned()));
            Some((on, installed?.grant(key, right)?))
        });
        given.collect()
    };
    let kinds = |wish: &athena_plugin_api::manifest::Wish| {
        let all = [Kind::Phone, Kind::Computer].into_iter();
        all.filter(|kind| {
            wish.is_for(*kind) && manifest.pages.iter().any(|page| page.kinds.contains(kind))
        })
        .collect()
    };
    let rights = manifest.rights.iter().map(|wish| ExtensionRight {
        id: wish.id.clone(),
        commands: match &wish.right {
            Right::Run(commands) => commands.iter().map(ToString::to_string).collect(),
        },
        why: say(&wish.why),
        kinds: kinds(wish),
        all: wish.right.is_all(),
        given: given(&wish.id),
    });
    Arc::new(Extension {
        id: manifest.id.clone(),
        name: say(&manifest.name),
        version: manifest.version.clone(),
        summary: say(&manifest.summary),
        author: manifest.author.clone(),
        licence: Licence {
            name: manifest.licence.name.clone(),
            link: manifest.licence.link.clone(),
            explains: say(&manifest.licence.explains),
            changes: say(&manifest.licence.changes),
        },
        notice: Notice {
            explains: say(&manifest.notice.explains),
            changes: say(&manifest.notice.changes),
        },
        digest: digest.to_owned(),
        source: manifest.source.clone(),
        picture: file
            .picture
            .clone()
            .and_then(|rgba| Face::new(PICTURE_SIDE, rgba)),
        pages: pages.collect(),
        rights: rights.collect(),
    })
}

impl<P: Place> Shelf<P> {
    pub fn new(kept: Kept, place: Arc<P>) -> Self {
        Self {
            kept: Arc::new(kept),
            place,
            state: Arc::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        held(&self.state)
    }

    /// Whether a page of this extension is open. It is closed: what is behind it is not that any more.
    fn close_page_of(&self, id: &str) {
        let mut state = self.state();
        let opened = state.opened.take_if(|page| page.installed.id() == id);
        // It ends without holding up whoever wants to know something meanwhile.
        drop(state);
        drop(opened);
    }
}

impl<P: Place> Extensions for Shelf<P> {
    fn list(&self) -> Arc<ExtensionList> {
        let (list, words) = (self.kept.list(), self.place.words());
        let mut state = self.state();
        if let Some((of, said_in, said)) = &state.said
            && Arc::ptr_eq(of, &list)
            && *said_in == words
        {
            return said.clone();
        }
        let extensions = list
            .extensions
            .iter()
            .map(|one| extension(&one.extension, &one.digest, words, Some(one)));
        let broken = list
            .broken
            .iter()
            .map(|(id, why)| (id.clone(), why.sentence()));
        let said = Arc::new(ExtensionList {
            extensions: extensions.collect(),
            broken: broken.collect(),
        });
        state.said = Some((list, words, said.clone()));
        said
    }

    fn choose(&self) {
        self.state().offered = None;
        let (kept, state, place) = (self.kept.clone(), self.state.clone(), self.place.clone());
        self.place.choose(Box::new(move |file| {
            let offered = file.and_then(|file| kept.offer(file));
            held(&state).offered = Some(offered);
            place.changed();
        }));
    }

    fn offered(&self) -> Option<Offered> {
        let words = self.place.words();
        Some(match self.state().offered.as_ref()? {
            Err(why) => Offered::Refused(why.clone()),
            Ok(offer) => Offered::Extension {
                extension: extension(&offer.extension, &offer.digest, words, None),
                instead_of: offer
                    .instead_of
                    .as_ref()
                    .map(|one| one.extension.manifest.version.clone()),
            },
        })
    }

    fn decline(&self) {
        self.state().offered = None;
    }

    fn install(&self, agreed: &str) -> Result<(), Sentence> {
        let offered = self.state().offered.take();
        let Some(Ok(offer)) = offered else {
            return Err(sentence!("There is nothing to install."));
        };
        self.close_page_of(&offer.extension.manifest.id);
        let installed = self.kept.install(&offer, agreed);
        if installed.is_err() {
            // It can be tried again.
            self.state().offered = Some(Ok(offer));
        }
        installed
    }

    fn allow(
        &self,
        id: &str,
        right: &str,
        on: &OpenedFor,
        grant: Option<Grant>,
    ) -> Result<(), Sentence> {
        // The next command is refused in any case. One that runs now ends with its page.
        if grant.is_none() {
            self.close_page_of(id);
        }
        self.kept.allow(id, right, key(on)?, grant)
    }

    fn take_back(&self, whose: &Whose) -> Result<(), Sentence> {
        self.close();
        self.kept.take_back(match whose {
            Whose::Extension(id) => Of::Extension(id),
            Whose::Device(on) => Of::Device(key(on)?),
        })
    }

    fn deeds(&self, most: usize) -> Vec<ExtensionDeed> {
        let now = self.kept.deeds_state();
        let mut state = self.state();
        let did = match &state.did {
            Some(did) if did.read == now => did.deeds.clone(),
            _ => {
                let deeds = Arc::new(self.kept.deeds());
                state.did = Some(Did {
                    read: now,
                    deeds: deeds.clone(),
                });
                deeds
            }
        };
        drop(state);
        let said = did.iter().take(most).map(|deed| ExtensionDeed {
            when: athena_app::ago(deed.at),
            name: deed.name.clone(),
            on: deed.device.as_ref().map(|_| deed.on.clone()),
            command: deed.command.clone(),
            end: match deed.end {
                End::Ran(Some(0)) => (sentence!("Done"), true),
                End::Ran(Some(code)) => (sentence!("Ended with {code}", code = code), false),
                End::Ran(None) => (sentence!("Ended"), true),
                End::Failed => (sentence!("Did not run"), false),
                End::Refused => (sentence!("You refused"), false),
            },
        });
        said.collect()
    }

    fn remove(&self, id: &str) -> Result<(), Sentence> {
        self.close_page_of(id);
        self.kept.remove(id)
    }

    fn open(&self, id: &str, page: &str, on: OpenedFor) -> Result<(), Sentence> {
        self.close();
        let list = self.kept.list();
        let gone = || sentence!("It is not installed any more.");
        let installed = list.find(id).ok_or_else(gone)?;
        let page = installed.extension.manifest.page(page).ok_or_else(gone)?;
        let for_it = match &on {
            OpenedFor::Nothing => None,
            OpenedFor::Here => Some(On {
                key: None,
                kind: P::HERE,
                name: String::new(),
            }),
            OpenedFor::Device(key) => {
                let known = self.place.known(key);
                let (kind, name) = known.ok_or(sentence!("This device is not known any more."))?;
                Some(On {
                    key: Some(key.clone()),
                    kind,
                    name,
                })
            }
        };
        let fits = match &for_it {
            None => page.kinds.is_empty(),
            Some(on) => page.kinds.contains(&on.kind),
        };
        if !fits {
            return Err(sentence!("This page is for other devices."));
        }
        let words = installed.words(self.place.words());
        let title = words.find(&page.title).unwrap_or(&page.title).to_owned();
        let open = Open::start(
            self.kept.clone(),
            self.place.clone(),
            installed.clone(),
            &page.id,
            for_it,
        );
        let installed = installed.clone();
        self.state().opened = Some(Opened {
            open,
            installed,
            page: page.id.clone(),
            title,
            on,
            trouble: None,
            said: None,
        });
        Ok(())
    }

    fn opened(&self) -> Option<OpenedPage> {
        let words = self.place.words();
        let list = self.kept.list();
        let mut state = self.state();
        let page = state.opened.as_mut()?;
        // As it is allowed now, unless another file is in its place.
        let installed = list
            .find(page.installed.id())
            .filter(|one| one.digest == page.installed.digest);
        let now = page.open.now();
        let shown = now.shown.map(|shown| match &page.said {
            Some((of, said_in, said)) if Arc::ptr_eq(of, &shown) && *said_in == words => {
                said.clone()
            }
            _ => {
                let said = Arc::new(shown.said_in(page.installed.words(words)));
                page.said = Some((shown, words, said.clone()));
                said
            }
        });
        Some(OpenedPage {
            extension: extension(
                &page.installed.extension,
                &page.installed.digest,
                words,
                installed.map(|one| &**one),
            ),
            question: now.question.map(|question| question.command),
            page: page.page.clone(),
            title: page.title.clone(),
            on: page.on.clone(),
            shown,
            busy: now.busy,
            ended: now.ended,
            trouble: page.trouble.clone(),
        })
    }

    fn tell(&self, call: Call) {
        if let Some(page) = &mut self.state().opened {
            page.trouble = None;
            page.open.tell(call);
        }
    }

    fn answer(&self, yes: bool) {
        if let Some(page) = &self.state().opened {
            page.open.answer(yes);
        }
    }

    fn save(&self, name: &str, file: Piece) {
        let mut state = self.state();
        let Some(page) = &mut state.opened else {
            return;
        };
        page.trouble = None;
        let shown = page.open.now().shown;
        let Some(file) = shown
            .as_ref()
            .and_then(|shown| shown.piece(file))
            .map(<[u8]>::to_vec)
        else {
            return;
        };
        drop(state);
        let (state, place) = (self.state.clone(), self.place.clone());
        self.place.save(
            name,
            file,
            Box::new(move |why| {
                if let Some(page) = &mut held(&state).opened {
                    page.trouble = Some(why);
                }
                place.changed();
            }),
        );
    }

    fn close(&self) {
        let opened = self.state().opened.take();
        drop(opened);
    }
}

#[cfg(all(test, unix))]
mod tests;
