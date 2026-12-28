//! What the system itself tells the person while no window of Athena is in front of them, and when. How it is said there is
//! the system's own: `announce.rs` of `athena-desktop` and of `athena-android`.
use crate::card_name;
use athena_api::{Sentence, sentence};
use athena_net::Permissions;
use std::time::{Duration, Instant};

/// A device that asks over and over is not told of more often.
const PAUSE: Duration = Duration::from_secs(10);

/// What there is to say about one matter.
pub struct Note {
    /// All that it tells of. The person is told again only when something new is among these.
    pub of: Vec<String>,
    pub title: Sentence,
    pub text: Sentence,
}

/// Devices ask to pair with this one.
pub fn asked(permissions: &Permissions) -> Option<Note> {
    let asking = permissions.pairings();
    let title = match asking.as_slice() {
        [] => return None,
        [one] => match card_name(permissions, &one.principal) {
            Some(name) => sentence!("{name} asks to pair", name = name),
            None => sentence!("A new device asks to pair"),
        },
        several => sentence!(
            "{count} device asks to pair",
            "{count} devices ask to pair",
            count = several.len()
        ),
    };
    Some(Note {
        // One that asks again is told of again.
        of: (asking.iter())
            .map(|one| format!("{:?} {}", one.principal, one.at))
            .collect(),
        title,
        text: sentence!("Open Athena to tap the numbers that the device shows."),
    })
}

/// One of the system's notifications, which says the latest of its matter.
#[derive(Default)]
pub struct Place {
    /// It is of no use once there is nothing to say any more. News is, until it is seen.
    passes: bool,
    /// What the person was told of, here or by a window in front of them.
    pub told: Vec<String>,
    /// The number the system gave it, while it is there.
    pub shown: Option<u32>,
    rests: Option<Instant>,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// The person is not told of everything yet.
    Say,
    /// Nor now, as they were told of something a moment ago.
    Wait(Instant),
    /// They see it elsewhere, or it is over.
    Close,
    Nothing,
}

impl Place {
    /// For who asks something as long as they wait.
    pub fn passing() -> Self {
        Self {
            passes: true,
            ..Default::default()
        }
    }

    /// For news, of which the person was told this much.
    pub fn news(told: Option<String>) -> Self {
        Self {
            told: told.into_iter().collect(),
            ..Default::default()
        }
    }

    /// What is to be done at `now`, when there is this to say. `seen`: a window tells them, or they do not want to be told.
    pub fn step(&mut self, note: Option<&Note>, seen: bool, now: Instant) -> Step {
        if let Some(note) = note {
            if !seen && note.of.iter().any(|one| !self.told.contains(one)) {
                return match self.rests.filter(|until| *until > now) {
                    Some(until) => Step::Wait(until),
                    None => Step::Say,
                };
            }
            self.told.clone_from(&note.of);
        }
        let over = seen || self.passes && note.is_none();
        match self.shown {
            Some(_) if over => Step::Close,
            _ => Step::Nothing,
        }
    }

    /// It was said, and has this number if the system said so.
    pub fn said(&mut self, note: Note, shown: Option<u32>, now: Instant) {
        (self.told, self.shown) = (note.of, shown);
        self.rests = Some(now + PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(of: &[&str]) -> Note {
        Note {
            of: of.iter().map(|one| (*one).to_owned()).collect(),
            title: Sentence::quoted("somebody"),
            text: Sentence::quoted("something"),
        }
    }

    /// What is done in this place, a minute after the other, when there is this to say and it is seen elsewhere or not.
    fn steps(place: &mut Place, all: &[(Option<&[&str]>, bool)]) -> Vec<Step> {
        let mut now = Instant::now();
        let step = |(of, seen): &(Option<&[&str]>, bool)| {
            now += Duration::from_secs(60);
            let note = of.map(note);
            let step = place.step(note.as_ref(), *seen, now);
            match (&step, note) {
                (Step::Say, Some(note)) => place.said(note, Some(7), now),
                (Step::Close, _) => place.shown = None,
                _ => {}
            }
            step
        };
        all.iter().map(step).collect()
    }

    #[test]
    fn who_asks_is_told_of_once_and_not_after_they_left() {
        use Step::*;
        let (ann, both, bob): (&[_], &[_], &[_]) = (&["ann"], &["ann", "bob"], &["bob"]);
        let all = [
            (Some(ann), false, Say),
            (Some(ann), false, Nothing),
            (Some(both), false, Say),
            (Some(bob), false, Nothing),
            (None, false, Close),
            (None, false, Nothing),
        ];
        let (what, wanted): (Vec<_>, Vec<_>) = all
            .into_iter()
            .map(|(of, seen, step)| ((of, seen), step))
            .unzip();
        assert_eq!(steps(&mut Place::passing(), &what), wanted);
    }

    #[test]
    fn what_a_window_in_front_tells_is_not_told_again() {
        use Step::*;
        let mut place = Place::passing();
        let ann: Option<&[_]> = Some(&["ann"]);
        let what = [(ann, true), (ann, false), (ann, true)];
        assert_eq!(steps(&mut place, &what), [Nothing, Nothing, Nothing]);
        let bob: Option<&[_]> = Some(&["bob"]);
        // They went to the window by themselves: the notification has nothing to add.
        assert_eq!(
            steps(&mut place, &[(bob, false), (bob, true)]),
            [Say, Close]
        );
    }

    #[test]
    fn news_is_told_once_and_stays_until_it_is_seen() {
        use Step::*;
        let mut place = Place::news(Some("one".to_owned()));
        let (one, two): (Option<&[_]>, Option<&[_]>) = (Some(&["one"]), Some(&["two"]));
        let what = [
            (one, false),
            (two, false),
            (None, false),
            (two, false),
            (None, true),
        ];
        assert_eq!(
            steps(&mut place, &what),
            [Nothing, Say, Nothing, Nothing, Close]
        );
    }

    #[test]
    fn a_device_that_asks_over_and_over_is_told_of_now_and_then() {
        let (mut place, now) = (Place::passing(), Instant::now());
        assert_eq!(place.step(Some(&note(&["first"])), false, now), Step::Say);
        place.said(note(&["first"]), Some(7), now);
        assert_eq!(place.step(None, false, now), Step::Close);
        place.shown = None;
        let again = note(&["second"]);
        assert_eq!(
            place.step(Some(&again), false, now),
            Step::Wait(now + PAUSE)
        );
        assert_eq!(place.step(Some(&again), false, now + PAUSE), Step::Say);
    }
}
