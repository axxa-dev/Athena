//! What is written on the screen.
//!
//! English stands in the code as whole sentences, and each is put in the person's language where it is drawn. A bare text
//! cannot be drawn: whoever writes it says whether it is a sentence (`t!`) or none ([`plain`]), so that no English stays on
//! the screen because nobody thought of it.
use athena_api::{Said, Sentence, languages::Words};
use std::borrow::Cow;

/// A sentence, by a short name as every line has one here: `t!("Forget {name}?", name = phone.name)`.
pub(crate) use athena_api::sentence as t;

/// Something to write.
#[derive(Clone)]
pub(crate) enum Text<'a> {
    Plain(Cow<'a, str>),
    Sentence(Cow<'a, Sentence>),
}

/// What reads the same in every language: a name, a number, a command.
pub(crate) fn plain<'a>(text: impl Into<Cow<'a, str>>) -> Text<'a> {
    Text::Plain(text.into())
}

impl Text<'_> {
    pub fn said_in(&self, words: Words) -> Cow<'_, str> {
        match self {
            Self::Plain(text) => Cow::Borrowed(text),
            Self::Sentence(sentence) => sentence.said_in(words),
        }
    }

    /// The same where nothing stands before it. What went wrong is mostly said to stand in another sentence, so a sentence
    /// gets its capital here; what is none keeps its own.
    pub fn begun_in(&self, words: Words) -> String {
        let text = self.said_in(words);
        let mut letters = text.chars();
        match (self, letters.next()) {
            (Self::Sentence(_), Some(first)) => first.to_uppercase().chain(letters).collect(),
            _ => text.into_owned(),
        }
    }
}

impl From<Sentence> for Text<'_> {
    fn from(sentence: Sentence) -> Self {
        Self::Sentence(Cow::Owned(sentence))
    }
}
impl<'a> From<&'a Sentence> for Text<'a> {
    fn from(sentence: &'a Sentence) -> Self {
        Self::Sentence(Cow::Borrowed(sentence))
    }
}
impl<'a> From<&'a Said> for Text<'a> {
    fn from(said: &'a Said) -> Self {
        match said {
            Said::Plain(text) => Self::Plain(Cow::Borrowed(text)),
            Said::Sentence(sentence) => sentence.into(),
        }
    }
}
/// What stands in a sentence may be either.
impl From<Text<'_>> for Said {
    fn from(text: Text<'_>) -> Self {
        match text {
            Text::Plain(text) => Self::Plain(text.into_owned()),
            Text::Sentence(sentence) => Self::Sentence(sentence.into_owned()),
        }
    }
}
