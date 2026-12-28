use super::*;
use std::{cell::Cell, collections::VecDeque, time::Instant};

/// The most lines of one on show. The whole of it is in the list.
const LINES: usize = 5;
/// The least that is left to read of one that was pointed at.
const STAYS: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Success,
    Error,
    Request,
}
struct Entry {
    id: u64,
    text: Said,
    kind: Kind,
    count: u32,
    posted: Instant,
    until: Cell<Option<Instant>>,
    /// Somebody points at it, and it waits for them.
    held: Cell<bool>,
}
impl Entry {
    fn is_live(&self, now: Instant) -> bool {
        let end = self.until.get();
        end.is_some_and(|end| end > now || self.held.get())
    }
    fn said_in(&self, words: Words) -> String {
        let text = Text::from(&self.text).begun_in(words);
        match self.count {
            0 | 1 => text,
            count => format!("×{count}  {text}"),
        }
    }
}
#[derive(Default)]
pub(super) struct Notices {
    entries: VecDeque<Entry>,
    serial: u64,
    /// Who waits for an answer, each request by a name of its own.
    asking: Vec<String>,
    /// Since when the window is not seen.
    unseen: Option<Instant>,
}
impl Notices {
    pub fn post(&mut self, text: impl Into<Said>, kind: Kind) {
        self.push(text.into(), kind, Instant::now());
    }
    /// The time of what is on show stands still while the window is not seen.
    pub fn seen(&mut self, seen: bool, now: Instant) {
        if !seen {
            self.unseen.get_or_insert(now);
        } else if let Some(since) = self.unseen.take() {
            for n in &self.entries {
                let from = since.max(n.posted);
                let end = n.until.get().filter(|_| n.is_live(from));
                if let Some(end) = end {
                    n.until.set(Some(end + now.saturating_duration_since(from)));
                }
            }
        }
    }
    fn push(&mut self, text: Said, kind: Kind, now: Instant) {
        let same = self.entries.iter().position(|n| {
            let at = self.unseen.map_or(now, |since| since.max(n.posted));
            n.kind == kind && n.text == text && n.is_live(at)
        });
        let count = same
            .and_then(|i| self.entries.remove(i))
            .map_or(1, |n| n.count.saturating_add(1));
        self.serial += 1;
        let seconds = match kind {
            Kind::Success => 4,
            Kind::Error => 10,
            Kind::Request => 8,
        };
        // As long as it takes to find and to read.
        let letters = Text::from(&text).said_in(Words::ENGLISH).chars().count();
        let lasts = Duration::from_secs(seconds.max(2 + letters as u64 / 15));
        self.entries.push_front(Entry {
            id: self.serial,
            text,
            kind,
            count,
            posted: now,
            until: Cell::new(Some(now + lasts)),
            held: Cell::default(),
        });
        self.entries.truncate(50);
    }
    /// `asking` names every request there is. One that took the place of another while nobody looked is as new as the first.
    pub fn requests(&mut self, asking: Vec<String>) {
        if asking != self.asking {
            self.entries.retain(|e| e.kind != Kind::Request);
            if !asking.is_empty() {
                let text = t!(
                    "{count} access request · Review",
                    "{count} access requests · Review",
                    count = asking.len()
                );
                self.post(text, Kind::Request);
            }
            self.asking = asking;
        }
    }
    pub fn dismiss(&mut self, id: u64) {
        if let Some(n) = self.entries.iter().find(|n| n.id == id) {
            n.until.set(None);
        }
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.entries.len()
    }
}
impl Ui<'_> {
    pub fn notices(&mut self, body: Rect) {
        let now = self.s.now();
        let desk = self.app.backend.is_computer();
        let width = (body.w - 20.).min(365.);
        let step = 19. * self.s.text_scale;
        let mut y = 8.;
        let entries = self.app.notices.entries.iter();
        for n in entries.filter(|n| n.is_live(now)).take(3) {
            let mut lines = self.broken(&n.said_in(self.app.words), width - 58.);
            if lines.len() > LINES {
                let rest = lines.split_off(LINES - 1);
                lines.push(rest.join(" "));
            }
            let high = (lines.len() as f32 * step + 12.).max(50.);
            if y + high > body.h {
                break;
            }
            let progress = self.s.entrance(n.posted, self.app.duration(260));
            let r = body.at(body.w - width - 10. + (1. - progress) * 32., y, width, high);
            let color = match n.kind {
                Kind::Success => self.p.ok,
                Kind::Error => self.p.danger,
                Kind::Request => self.p.gold,
            };
            if desk {
                // A terminal under it takes the mouse before anything that is only pressed.
                self.s.inert(r, |_| {});
            }
            let destination = if desk { Page::Computer } else { Page::Access };
            let leads = Action::ViewNotice(n.id, destination, n.kind == Kind::Request);
            let whole = self.surface(r, leads, self.p.raised);
            self.s.quad(r.at(6., 12., 3., r.h - 24.), 2., color);
            let top = (r.h - lines.len() as f32 * step) / 2.;
            for (at, line) in lines.iter().enumerate() {
                let line_at = r.at(17., top + at as f32 * step, r.w - 58., step);
                self.label(line_at, plain(&**line), 13., self.p.ink);
            }
            let clear = Action::ClearNotice(n.id);
            self.button(r.at(r.w - 40., 4., 38., 42.), plain("×"), clear, false);
            let gone = self.ids.current.last().map_or(whole, |(id, _)| *id);
            let feedback = &self.s.feedback;
            let pointed = [feedback.hovered, feedback.focused];
            let held = [whole, gone].iter().any(|id| pointed.contains(&Some(*id)));
            if n.held.replace(held) || held {
                n.until.set(n.until.get().max(Some(now + STAYS)));
            }
            if let Some(end) = n.until.get().filter(|_| !held) {
                self.s.request_frame_in(end - now);
            }
            y += high + 6.;
        }
    }
    pub fn notice_history(&mut self) {
        let entries = &self.app.notices.entries;
        if entries.is_empty() {
            return;
        }
        if self.selector(
            "notices",
            t!("Notifications"),
            plain(entries.len().to_string()),
        ) {
            for n in entries {
                let color = match n.kind {
                    Kind::Success => self.p.ok,
                    Kind::Error => self.p.danger,
                    Kind::Request => self.p.gold,
                };
                self.paragraph(plain(n.said_in(self.app.words)), color);
            }
            self.group([(t!("Clear history"), Action::ClearNotices, false)]);
        }
    }
}
#[test]
fn an_error_begins_as_a_sentence_and_a_name_stays_as_it_is() {
    let mut list = Notices::default();
    let reason = t!("the device sleeps");
    list.post(reason, Kind::Error);
    assert_eq!(list.entries[0].said_in(Words::ENGLISH), "The device sleeps");
    list.post("adb", Kind::Error);
    list.post("adb", Kind::Error);
    assert_eq!(list.entries[0].said_in(Words::ENGLISH), "×2  adb");
}
#[test]
fn a_long_reason_is_told_whole_and_waits_for_whoever_points_at_it() {
    let app = App::new(Arc::new(tests::PhoneFixture::default()), None).unwrap();
    let mut window = xen::Headless::new(app, 390, 810);
    let reason = "The device did not answer in time. It may be asleep, or in a network that lets nothing \
                  through but pages of the web. Wake it, and try again. 1-of-its-own";
    let app = window.app_mut();
    app.notices.post("Copied", Kind::Success);
    app.notices.post(reason, Kind::Error);
    window.frame();
    let told = |window: &xen::Headless<App>, word: &str| window.scene().text.contains(word);
    window.advance(Duration::from_secs(1));
    window.frame();
    assert!(reason.split(' ').all(|word| told(&window, word)));
    window.move_to(xen::Pointer::Mouse, 200., 100.);
    window.frame();
    // No frame is painted while nothing changes.
    window.advance(Duration::from_secs(60));
    window.frame();
    assert!(told(&window, "1-of-its-own") && !told(&window, "Copied"));
    window.move_to(xen::Pointer::Mouse, 200., 700.);
    window.frame();
    window.advance(STAYS / 2);
    window.frame();
    assert!(told(&window, "1-of-its-own"));
    window.advance(STAYS);
    window.frame();
    assert!(!told(&window, "1-of-its-own") && !told(&window, "\u{2026}"));
    // One without an end leaves room for the page, and says that there is more.
    let endless = "word ".repeat(200);
    window.app_mut().notices.post(endless, Kind::Error);
    window.frame();
    assert!(told(&window, "\u{2026}"));
}
#[test]
fn what_was_told_to_a_hidden_window_is_there_when_it_is_seen_again() {
    let mut list = Notices::default();
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    list.push("before".into(), Kind::Success, start);
    list.push("gone".into(), Kind::Success, start);
    list.dismiss(2);
    list.seen(false, after(1));
    list.push("meanwhile".into(), Kind::Error, after(30));
    list.seen(false, after(40));
    list.push("meanwhile".into(), Kind::Error, after(50));
    list.seen(true, after(60));
    let told = |list: &Notices, now| {
        let live = list.entries.iter().filter(|n| n.is_live(now));
        live.map(|n| n.said_in(Words::ENGLISH)).collect::<Vec<_>>()
    };
    assert_eq!(told(&list, after(62)), ["×2  meanwhile", "before"]);
    assert_eq!(told(&list, after(64)), ["×2  meanwhile"]);
    assert!(told(&list, after(71)).is_empty());
    list.seen(true, after(80));
    assert!(told(&list, after(80)).is_empty());
}
#[test]
fn group_only_live_notices_and_bound_history() {
    let mut list = Notices::default();
    let now = Instant::now();
    list.push("a".into(), Kind::Success, now);
    list.push("a".into(), Kind::Success, now);
    assert_eq!(list.entries[0].count, 2);
    list.dismiss(2);
    list.push("a".into(), Kind::Success, now);
    assert_eq!(list.entries[0].count, 1);
    list.push("a".into(), Kind::Success, now + Duration::from_secs(5));
    assert_eq!(list.entries.len(), 3);
    for i in 0..70 {
        list.push(i.to_string().into(), Kind::Error, now);
    }
    assert_eq!(list.entries.len(), 50);
    assert_eq!(list.entries.back().unwrap().text, "20".into());
}
#[test]
fn a_request_in_the_place_of_another_is_told_of_and_an_answered_one_is_not() {
    let mut list = Notices::default();
    let told = |list: &Notices| {
        let asked = |entry: &&Entry| entry.kind == Kind::Request;
        list.entries.iter().find(asked).map(|entry| entry.id)
    };
    list.requests(vec!["first".into()]);
    let first = told(&list).unwrap();
    list.requests(vec!["first".into()]);
    assert_eq!(told(&list), Some(first));
    list.dismiss(first);
    list.requests(vec!["second".into()]);
    let second = list.entries.front().unwrap();
    assert!(second.id != first && second.until.get().is_some());
    list.requests(Vec::new());
    assert_eq!(told(&list), None);
}
