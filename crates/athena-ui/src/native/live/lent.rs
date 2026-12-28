//! What a terminal that another application shows is asked for, beside what Athena's own page asks of one: what it is
//! called, whether it was left, where it is, and to go along with what is around it.
use super::*;
use crate::desktop::Shell;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

/// How long the person has to have typed nothing before a line they sent is given up for them.
pub const JUST: Duration = Duration::from_millis(200);
/// After this a shell that reads a line again has done what it was told, or could not.
const DONE: Duration = Duration::from_millis(500);
/// How long a shell may take until it reads its next line.
const LATE: Duration = Duration::from_secs(10);

/// How many rows and columns a terminal has in `area`.
pub fn fits(app: &App, zoom: f32, area: Rect) -> (u16, u16) {
    Grid::new(app, zoom).size(area)
}

impl Live {
    /// Whether anything came from the shell since this was asked last.
    pub fn stirred(&self) -> bool {
        self.stirred.swap(false, Ordering::AcqRel)
    }

    /// What the shell calls its window, if it said so since this was asked last.
    pub fn title(&self) -> Option<String> {
        self.display().vt.callbacks_mut().title.take()
    }

    /// Whether the shell was left, as with `exit`. One that ends in trouble before anybody could have typed has
    /// something to say, and is not.
    pub fn left(&self) -> bool {
        match self.display().end {
            Some(Ok(code)) => code == Some(0) || self.typed.is_some(),
            _ => false,
        }
    }

    pub fn has_ended(&self) -> bool {
        self.display().end.is_some()
    }

    /// The folder the shell is in: by its name in `known`, if it is one of those.
    pub fn folder(&self, known: &[&Path]) -> Option<PathBuf> {
        let shell = self.own.get().filter(|_| !self.has_ended())?;
        shell.folder(known)
    }

    /// Files were let go over it: their names go into the line that is written, and nothing is sent.
    pub fn given(&mut self, files: &[PathBuf]) -> Result<(), Sentence> {
        let shell = self.own.get().ok_or(t!("The shell has not begun yet"))?;
        let names = shell.names(files);
        let names = names.ok_or(t!("A file with such a name cannot be written in a line"))? + " ";
        if self.active(TermKey::Compose) {
            self.composer.get_mut().editor().insert(&names);
            return Ok(());
        }
        self.pasted(&names)
    }

    /// How the line stands, while the shell reads one. What the person composes for it is as good as in it.
    fn line(&self, shell: &dyn Shell) -> Option<Line> {
        let drafts = !self.composer.borrow().text().is_empty();
        let line = {
            let d = self.display();
            let says = d.vt.callbacks();
            if d.end.is_some() || !d.vt.screen().bracketed_paste() || says.reads == Some(false) {
                return None;
            }
            match says.line {
                _ if drafts => Line::Begun,
                // One that says when it runs something ran nothing since: it asks for the rest of the line.
                Line::Sent if says.reads.is_some() => Line::Begun,
                line => line,
            }
        };
        shell.reads().then_some(line)
    }

    /// Types this for the person, in a line with nothing in it, and leaves such a line behind.
    fn say(&mut self, words: &str) -> bool {
        let said = Self::enqueue(&self.input, words.as_bytes().to_vec()).is_ok();
        if said {
            self.display().vt.callbacks_mut().line = Line::Empty;
        }
        said
    }

    fn heard(&self) -> u64 {
        self.display().vt.callbacks().heard
    }
}

/// How a terminal goes along from folder to folder with the application around it.
///
/// A shell is told so in a line, as whoever sits there would do it. So it is told while it reads one, and only if nothing
/// of the person's is in that. Otherwise the terminal stays where it is, also later: what they run and write was meant for
/// the folder it is in.
pub struct Way {
    /// Where to, once the shell has done what it was told before, and since when.
    wanted: Option<(PathBuf, Instant)>,
    /// What was asked for last, by the name it has over there.
    pub asked: Option<PathBuf>,
    told: Option<Step>,
}
/// Something the shell was told, and has not done yet as far as anybody knows.
struct Step {
    /// The folder it is in afterwards, if that is known.
    to: Option<PathBuf>,
    since: Instant,
    /// How often something had come from the shell by then.
    heard: u64,
}

impl Way {
    /// That of a shell that begins in `folder`, or in the person's own. Until it reads its first line it is under way.
    pub fn new(folder: Option<PathBuf>) -> Self {
        let told = Step {
            to: folder.clone(),
            since: Instant::now(),
            heard: 0,
        };
        Self {
            wanted: None,
            asked: folder,
            told: Some(told),
        }
    }

    /// The application around it went to this folder.
    pub fn turn(&mut self, live: &mut Live, folder: PathBuf) {
        self.asked = Some(folder.clone());
        self.wanted = Some((folder, Instant::now()));
        self.go_on(live);
    }

    /// Something came from the shell: it may read a line by now.
    pub fn go_on(&mut self, live: &mut Live) {
        let Some(shell) = live.own.get().cloned() else {
            return;
        };
        let is_in = |folder: &Path| shell.folder(&[folder]).as_deref() == Some(folder);
        let line = live.line(&*shell);
        if let Some(told) = &self.told {
            let passed = told.since.elapsed();
            let did = live.heard() > told.heard && told.to.as_deref().is_none_or(is_in);
            if !(line.is_some() && (did || passed > DONE)) && passed < LATE {
                return;
            }
            self.told = None;
        }
        let Some((to, asked)) = self.wanted.take() else {
            return;
        };
        // Whoever wrote something meanwhile did so for the folder the shell was going to.
        if live.typed.is_some_and(|last| last > asked) || is_in(&to) {
            return;
        }
        let (Some(line), Some(way)) = (line, shell.way_to(&to)) else {
            return;
        };
        let step = |to| Step {
            to,
            since: Instant::now(),
            heard: live.heard(),
        };
        match line {
            Line::Begun => {}
            Line::Empty => {
                let step = step(Some(to));
                // As something pasted: no key is pressed that the person gave another meaning.
                if live.say(&format!("\x1b[200~{way}\x1b[201~\r")) {
                    self.told = Some(step);
                }
            }
            // It may ask for the rest of what was sent, and does not say so. Ctrl+C has it ask for a new line either way,
            // and that is waited for: some shells forget what is typed right behind it.
            Line::Sent => {
                let step = step(None);
                let rests = live.typed.is_none_or(|last| last.elapsed() > JUST);
                if rests && live.say("\x03") {
                    self.told = Some(step);
                    self.wanted = Some((to, asked));
                }
            }
        }
    }
}
