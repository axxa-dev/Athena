//! What stands on a page. An extension says what there is, from top to bottom, and Athena shows it: in the theme, the size
//! and the language of the person, for a mouse, a finger, a keyboard and a reader.
#[cfg(feature = "host")]
use crate::file::OwnWords;
use athena_api::Said;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The most parts of one screen.
pub const MOST_PARTS: usize = 4096;
/// The most options of one choice.
pub const MOST_OPTIONS: usize = 6;
/// The most buttons beside each other.
pub const MOST_BUTTONS: usize = 4;
/// The most pixels of one picture.
pub const MOST_PIXELS: u32 = 2 * 1024 * 1024;

/// Everything on a page.
#[derive(Clone, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    /// What it is called, when that is not the title of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Said>,
    /// It has a way back to another one of the same page: the extension [hears](crate::Call::Back) of it. Without this going
    /// back leaves the page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub back: bool,
    /// From top to bottom.
    #[serde(default)]
    pub parts: Vec<Part>,
    /// What the pictures and the files are pieces of. It goes beside the rest.
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

/// One thing on a page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Part {
    /// What the parts after it are about.
    Heading(Said),
    /// A paragraph.
    Text(Said),
    /// Something the person has to see.
    Note {
        /// What it means.
        tone: Tone,
        /// What it says.
        text: Said,
    },
    /// Something and what it is: "Battery", "80%".
    Pair {
        /// Something.
        name: Said,
        /// What it is.
        value: Said,
    },
    /// How much there is of something: a battery, a disk.
    Meter {
        /// Of what.
        name: Said,
        /// How much, in words.
        value: Said,
        /// How much of a hundred.
        percent: u8,
    },
    /// One of a list.
    Row {
        /// What it is.
        title: Said,
        /// What more there is to say of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<Said>,
        /// What a press on it does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        does: Option<Does>,
    },
    /// Buttons beside each other, at most [`MOST_BUTTONS`].
    Buttons(Vec<Button>),
    /// A switch.
    Switch {
        /// What it is called when it is [turned](crate::Call::Turned).
        id: String,
        /// What it is for.
        title: Said,
        /// How it stands.
        on: bool,
    },
    /// One of a few, at most [`MOST_OPTIONS`].
    Choice {
        /// What it is called when another is [chosen](crate::Call::Chosen).
        id: String,
        /// Which there are.
        options: Vec<Choose>,
        /// The `id` of the one that is chosen.
        chosen: String,
    },
    /// A line to write in.
    Field {
        /// What it is called when something is [written](crate::Call::Written).
        id: String,
        /// What it is for, shown while it is empty.
        title: Said,
        /// What is in it when it is first shown. What the person writes stays after that, whatever is here.
        #[serde(default)]
        text: String,
    },
    /// A picture, as large as there is room for it.
    Picture {
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
        /// Red, green, blue and how solid, a byte each, row after row.
        rgba: Piece,
        /// What it is of, for whoever does not see it.
        title: Said,
    },
}

/// What a note means.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// It is as it should be.
    Good,
    /// Something to mind.
    Warn,
    /// It did not work.
    Bad,
}

/// One that can be chosen.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choose {
    /// What the extension calls it.
    pub id: String,
    /// What the person reads.
    pub title: Said,
}

/// Something to press.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    /// What it says.
    pub title: Said,
    /// How it looks.
    #[serde(default, skip_serializing_if = "Look::is_plain")]
    pub look: Look,
    /// What it does.
    pub does: Does,
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// As any other.
    #[default]
    Plain,
    /// What a person most likely came for. One on a screen.
    Main,
    /// Something is lost by it.
    Danger,
}

impl Look {
    fn is_plain(&self) -> bool {
        *self == Self::Plain
    }
}

/// What a press does. All but the first is done by Athena, there and then: the press is the permission, and the extension
/// is not told.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Does {
    /// The extension [hears](crate::Call::Pressed) this.
    Tell(String),
    /// Copies this.
    Copy(String),
    /// Saves a file, where the person says.
    Save {
        /// The name it is offered under, with its ending.
        name: String,
        /// What is in it.
        file: Piece,
    },
}

/// A piece of the bytes that go beside a screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    /// Where it begins.
    pub at: u32,
    /// How long it is.
    pub length: u32,
}

/// A screen that was checked, for whoever shows it.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Shown {
    /// Without its bytes.
    pub screen: Screen,
    /// What the pictures and files are pieces of.
    pub bytes: Arc<[u8]>,
}

impl Shown {
    /// Checks a screen. The error is what is wrong with it, for its author.
    pub fn new(mut screen: Screen) -> Result<Self, String> {
        screen.check()?;
        let bytes = std::mem::take(&mut screen.bytes).into();
        Ok(Self { screen, bytes })
    }

    /// The bytes of a piece. None when there are no such.
    pub fn piece(&self, piece: Piece) -> Option<&[u8]> {
        cut(&self.bytes, piece)
    }

    /// The same with every sentence in the language of `words`.
    #[cfg(feature = "host")]
    pub fn said_in(&self, words: OwnWords<'_>) -> Self {
        let mut said = self.clone();
        said.screen.say(words);
        said
    }
}

fn cut(bytes: &[u8], piece: Piece) -> Option<&[u8]> {
    bytes.get(piece.at as usize..)?.get(..piece.length as usize)
}

impl Button {
    /// A button like any other.
    pub fn new(title: impl Into<Said>, does: Does) -> Self {
        Self {
            title: title.into(),
            look: Look::Plain,
            does,
        }
    }

    /// The one a person most likely came for.
    pub fn main(self) -> Self {
        Self {
            look: Look::Main,
            ..self
        }
    }

    /// One by which something is lost. Athena asks the person before the first command it leads to, whatever they allowed.
    pub fn danger(self) -> Self {
        Self {
            look: Look::Danger,
            ..self
        }
    }
}

impl Screen {
    /// Puts bytes beside the screen, for a picture or a file.
    pub fn put(&mut self, bytes: &[u8]) -> Piece {
        let piece = Piece {
            at: self.bytes.len() as u32,
            length: bytes.len() as u32,
        };
        self.bytes.extend_from_slice(bytes);
        piece
    }

    /// The bytes of a piece. None when there are no such.
    pub fn piece(&self, piece: Piece) -> Option<&[u8]> {
        cut(&self.bytes, piece)
    }

    /// Whether it can be shown. The error is what is wrong with it, for its author.
    pub fn check(&self) -> Result<(), String> {
        if self.parts.len() > MOST_PARTS {
            return Err(format!("a screen has at most {MOST_PARTS} parts"));
        }
        for part in &self.parts {
            match part {
                Part::Picture {
                    width,
                    height,
                    rgba,
                    ..
                } => {
                    let pixels = width
                        .checked_mul(*height)
                        .filter(|pixels| (1..=MOST_PIXELS).contains(pixels));
                    let pixels = pixels.ok_or(format!(
                        "a picture has 1 to {MOST_PIXELS} pixels, not {width} × {height}"
                    ))?;
                    if self
                        .piece(*rgba)
                        .is_none_or(|rgba| rgba.len() != pixels as usize * 4)
                    {
                        return Err(format!(
                            "the pixels of a picture of {width} × {height} are not there"
                        ));
                    }
                }
                Part::Buttons(buttons) if !(1..=MOST_BUTTONS).contains(&buttons.len()) => {
                    return Err(format!(
                        "there are 1 to {MOST_BUTTONS} buttons beside each other"
                    ));
                }
                Part::Buttons(buttons) => buttons
                    .iter()
                    .try_for_each(|button| self.can(&button.does))?,
                Part::Row {
                    does: Some(does), ..
                } => self.can(does)?,
                Part::Meter { percent, .. } if *percent > 100 => {
                    return Err(format!("there is no {percent} of a hundred"));
                }
                Part::Choice {
                    options, chosen, ..
                } => {
                    if !(2..=MOST_OPTIONS).contains(&options.len()) {
                        return Err(format!("a choice is among 2 to {MOST_OPTIONS}"));
                    }
                    if !options.iter().any(|option| option.id == *chosen) {
                        return Err(format!("`{chosen}` is chosen and is no option"));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn can(&self, does: &Does) -> Result<(), String> {
        let Does::Save { name, file } = does else {
            return Ok(());
        };
        if name.is_empty()
            || name.len() > 200
            || name.starts_with('.')
            || name.contains(['/', '\\', ':', '\0'])
        {
            return Err(format!("`{name}` is not the name of a file"));
        }
        self.piece(*file)
            .map(drop)
            .ok_or(format!("the bytes of the file `{name}` are not there"))
    }

    /// Every sentence in it, in the language of `words`.
    #[cfg(feature = "host")]
    pub fn say(&mut self, words: OwnWords<'_>) {
        let mut say = |said: &mut Said| {
            if let Said::Sentence(sentence) = said {
                *said = Said::Plain(sentence.said_in(words).into_owned());
            }
        };
        self.title.iter_mut().for_each(&mut say);
        for part in &mut self.parts {
            match part {
                Part::Heading(text)
                | Part::Text(text)
                | Part::Note { text, .. }
                | Part::Switch { title: text, .. }
                | Part::Field { title: text, .. }
                | Part::Picture { title: text, .. } => say(text),
                Part::Pair { name, value } | Part::Meter { name, value, .. } => {
                    [name, value].into_iter().for_each(&mut say);
                }
                Part::Row { title, detail, .. } => {
                    say(title);
                    detail.iter_mut().for_each(&mut say);
                }
                Part::Buttons(buttons) => {
                    for button in buttons {
                        say(&mut button.title);
                    }
                }
                Part::Choice { options, .. } => {
                    options.iter_mut().for_each(|option| say(&mut option.title))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use athena_api::sentence;

    fn with(part: Part, bytes: usize) -> Screen {
        Screen {
            parts: vec![part],
            bytes: vec![0; bytes],
            ..Default::default()
        }
    }

    /// See the same of the calls: this is what every extension out there writes.
    #[test]
    fn the_words_of_a_screen_stay() {
        let screen = Screen {
            title: Some("Files".into()),
            back: true,
            parts: vec![
                Part::Heading(sentence!("Storage").into()),
                Part::Pair {
                    name: "a".into(),
                    value: "b".into(),
                },
                Part::Row {
                    title: "a".into(),
                    detail: None,
                    does: Some(Does::Tell("open:a".into())),
                },
                Part::Buttons(vec![Button {
                    title: "Remove".into(),
                    look: Look::Danger,
                    does: Does::Copy("a".into()),
                }]),
                Part::Switch {
                    id: "a".into(),
                    title: "b".into(),
                    on: false,
                },
                Part::Choice {
                    id: "a".into(),
                    options: vec![Choose {
                        id: "b".into(),
                        title: "c".into(),
                    }],
                    chosen: "b".into(),
                },
                Part::Picture {
                    width: 1,
                    height: 1,
                    rgba: Piece { at: 0, length: 4 },
                    title: "a".into(),
                },
            ],
            bytes: Vec::new(),
        };
        let text = concat!(
            r#"{"title":"Files","back":true,"parts":["#,
            r#"{"heading":{"text":"Storage"}},"#,
            r#"{"pair":{"name":"a","value":"b"}},"#,
            r#"{"row":{"title":"a","does":{"tell":"open:a"}}},"#,
            r#"{"buttons":[{"title":"Remove","look":"danger","does":{"copy":"a"}}]},"#,
            r#"{"switch":{"id":"a","title":"b","on":false}},"#,
            r#"{"choice":{"id":"a","options":[{"id":"b","title":"c"}],"chosen":"b"}},"#,
            r#"{"picture":{"width":1,"height":1,"rgba":{"at":0,"length":4},"title":"a"}}]}"#,
        );
        assert_eq!(serde_json::to_string(&screen).unwrap(), text);
        assert_eq!(serde_json::from_str::<Screen>(text).unwrap(), screen);
        // An extension that knows a part this Athena does not is told, not shown in pieces.
        assert!(serde_json::from_str::<Screen>(r#"{"parts":[{"film":"a"}]}"#).is_err());
    }

    #[test]
    fn a_picture_or_a_file_without_its_bytes_is_not_shown() {
        let picture = |width, height, at, length| Part::Picture {
            width,
            height,
            rgba: Piece { at, length },
            title: Said::default(),
        };
        assert_eq!(with(picture(2, 2, 4, 16), 20).check(), Ok(()));
        for (part, bytes) in [
            (picture(2, 2, 5, 16), 20),
            (picture(2, 2, 0, 15), 20),
            (picture(0, 2, 0, 0), 20),
            (picture(65_536, 65_536, 0, 0), 20),
            (picture(2, 2, u32::MAX, u32::MAX), 20),
        ] {
            assert!(with(part, bytes).check().is_err());
        }
        let save = |name: &str, length| Part::Row {
            title: Said::default(),
            detail: None,
            does: Some(Does::Save {
                name: name.into(),
                file: Piece { at: 0, length },
            }),
        };
        assert_eq!(with(save("a.png", 3), 3).check(), Ok(()));
        for (name, length) in [
            ("a.png", 4),
            ("../a", 3),
            ("a/b", 3),
            ("C:a", 3),
            (".a", 3),
            ("", 3),
        ] {
            assert!(with(save(name, length), 3).check().is_err(), "{name}");
        }
    }
}
