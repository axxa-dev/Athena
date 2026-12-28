//! What the interface needs of the extensions. It shows what stands on a page of one, and tells what a person does there.
//! Who runs an extension, what it may do and what becomes of a press is settled behind [`Extensions`].
use crate::Face;
use athena_api::Sentence;
use athena_plugin_api::{
    Call, Kind,
    manifest::{Grant, Licence, Notice},
    screen::{Piece, Shown},
};
use std::{sync::Arc, time::Instant};

/// A page an extension adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionPage {
    /// What the extension calls it.
    pub id: String,
    pub title: String,
    /// The devices it can be opened for. With none it is for no device.
    pub kinds: Vec<Kind>,
}

/// A right an extension asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionRight {
    /// What the extension calls it.
    pub id: String,
    /// The commands it lets the extension run, as its manifest writes them.
    pub commands: Vec<String>,
    /// Why, in the words of whoever made the extension.
    pub why: String,
    /// The kinds of device it is of use on.
    pub kinds: Vec<Kind>,
    /// With it the extension can do anything on a device.
    pub all: bool,
    /// The devices it is given for, and how.
    pub given: Vec<(OpenedFor, Grant)>,
}

impl ExtensionRight {
    /// How it is given for this device, if it is.
    pub fn grant(&self, on: &OpenedFor) -> Option<Grant> {
        let given = self.given.iter().find(|(device, _)| device == on);
        given.map(|(_, grant)| *grant)
    }
}

/// An extension. What it says of itself is in the person's language as far as it has that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub summary: String,
    pub author: String,
    pub licence: Licence,
    pub notice: Notice,
    /// Of its file.
    pub digest: String,
    /// Where its source is.
    pub source: Option<String>,
    pub picture: Option<Face>,
    pub pages: Vec<ExtensionPage>,
    pub rights: Vec<ExtensionRight>,
}

/// What is installed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionList {
    /// By their names.
    pub extensions: Vec<Arc<Extension>>,
    /// Files that are no extension this Athena can read: what they are called, and why.
    pub broken: Vec<(String, Sentence)>,
}

/// The file the person chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offered {
    /// It can be installed.
    Extension {
        extension: Arc<Extension>,
        /// The version of the one whose place it takes.
        instead_of: Option<String>,
    },
    /// It cannot.
    Refused(Sentence),
}

/// What a page is opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenedFor {
    /// No device.
    Nothing,
    /// The device Athena runs on.
    Here,
    /// One of the others, by its key.
    Device(String),
}

/// Whose rights are taken back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// All of the extension with this id.
    Extension(String),
    /// All that any has on this device.
    Device(OpenedFor),
}

/// Something an extension did, or was not let do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionDeed {
    /// When, in words.
    pub when: Sentence,
    /// Whose, as it was called then.
    pub name: String,
    /// The device, as it was called then. None is the one Athena runs on.
    pub on: Option<String>,
    pub command: String,
    /// What came of it, and whether that is what it is for.
    pub end: (Sentence, bool),
}

/// The page of an extension that is open.
#[derive(Clone, Debug)]
pub struct OpenedPage {
    pub extension: Arc<Extension>,
    /// Which page, as the extension calls it.
    pub page: String,
    pub title: String,
    pub on: OpenedFor,
    /// What stands on it. None until the extension said it.
    pub shown: Option<Arc<Shown>>,
    /// The command it is about to run, when the person is to say whether it may.
    pub question: Option<String>,
    /// Since when it is doing something.
    pub busy: Option<Instant>,
    /// Why it is over.
    pub ended: Option<Sentence>,
    /// What came of a press, when Athena did not do what it is for.
    pub trouble: Option<Sentence>,
}

/// The extensions of this device. Calls return at once; [`crate::Backend::changes`] tells when something is different.
pub trait Extensions: Send + Sync {
    fn list(&self) -> Arc<ExtensionList>;

    /// Have the person choose a file, which is [`offered`](Self::offered) then.
    fn choose(&self);
    fn offered(&self) -> Option<Offered>;
    /// Let go of the file that is offered.
    fn decline(&self);
    /// Install the extension that is offered. It may do nothing then. `agreed` is the digest of the one whose licence and
    /// notice the person agreed to.
    fn install(&self, agreed: &str) -> Result<(), Sentence>;
    /// Give a right for a device, or with no `grant` take it back.
    fn allow(
        &self,
        id: &str,
        right: &str,
        on: &OpenedFor,
        grant: Option<Grant>,
    ) -> Result<(), Sentence>;
    fn take_back(&self, whose: &Whose) -> Result<(), Sentence>;
    /// What the extensions did, the last one first, and not more than `most` of it.
    fn deeds(&self, most: usize) -> Vec<ExtensionDeed>;
    /// Let go of an extension and of everything it kept.
    fn remove(&self, id: &str) -> Result<(), Sentence>;

    /// Open a page of an extension, in place of the one that is open.
    fn open(&self, id: &str, page: &str, on: OpenedFor) -> Result<(), Sentence>;
    fn opened(&self) -> Option<OpenedPage>;
    /// Tell the page what the person did on it.
    fn tell(&self, call: Call);
    /// Say whether the page may run what it asks about.
    fn answer(&self, yes: bool);
    /// Save a file the page gives, where the person says.
    fn save(&self, name: &str, file: Piece);
    /// Close the page. Whatever it is doing ends.
    fn close(&self);
}
