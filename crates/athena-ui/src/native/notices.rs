use super::*;
use std::{collections::VecDeque, time::Instant};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Success,
    Error,
    Request,
}
struct Entry {
    id: u64,
    text: String,
    kind: Kind,
    count: u32,
    posted: Instant,
    until: Option<Instant>,
}
#[derive(Default)]
pub(super) struct Notices {
    entries: VecDeque<Entry>,
    serial: u64,
    pending: usize,
}
impl Notices {
    pub fn post(&mut self, text: impl Into<String>, kind: Kind) {
        self.push(text.into(), kind, Instant::now());
    }
    fn push(&mut self, text: String, kind: Kind, now: Instant) {
        let same = self
            .entries
            .iter()
            .position(|n| n.kind == kind && n.text == text && n.until.is_some_and(|end| end > now));
        let count = same
            .and_then(|i| self.entries.remove(i))
            .map_or(1, |n| n.count.saturating_add(1));
        self.serial += 1;
        let seconds = match kind {
            Kind::Success => 4,
            Kind::Error => 10,
            Kind::Request => 8,
        };
        self.entries.push_front(Entry {
            id: self.serial,
            text,
            kind,
            count,
            posted: now,
            until: Some(now + Duration::from_secs(seconds)),
        });
        self.entries.truncate(50);
    }
    pub fn requests(&mut self, count: usize) {
        if count != self.pending {
            self.entries.retain(|e| e.kind != Kind::Request);
            if count != 0 {
                self.post(format!("Access requests: {count} · Review"), Kind::Request);
            }
            self.pending = count;
        }
    }
    pub fn dismiss(&mut self, id: u64) {
        if let Some(n) = self.entries.iter_mut().find(|n| n.id == id) {
            n.until = None;
        }
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
impl Ui<'_> {
    pub fn notices(&mut self, body: Rect) {
        let now = self.s.now();
        let desk = self.app.backend.is_computer();
        let width = (body.w - 20.).min(365.);
        let mut y = 8.;
        for n in self
            .app
            .notices
            .entries
            .iter()
            .filter(|n| n.until.is_some_and(|end| end > now))
            .take(3)
        {
            if y + 52. > body.h {
                break;
            }
            let end = n.until.unwrap();
            self.s.request_frame_in(end - now);
            let progress = self.s.entrance(n.posted, self.app.duration(260));
            let r = body.at(body.w - width - 10. + (1. - progress) * 32., y, width, 50.);
            let color = match n.kind {
                Kind::Success => self.p.ok,
                Kind::Error => self.p.danger,
                Kind::Request => self.p.gold,
            };
            let destination = if desk { Page::Computer } else { Page::Access };
            self.surface(
                r,
                Action::ViewNotice(n.id, destination, n.kind == Kind::Request),
                self.p.raised,
            );
            self.s.quad(r.at(6., 12., 3., 26.), 2., color);
            let count = if n.count > 1 {
                format!("×{}  ", n.count)
            } else {
                String::new()
            };
            xen::Label::new(&format!("{count}{}", n.text), 13., self.p.ink)
                .shrink_to_fit(11.)
                .paint(self.s, r.at(17., 0., r.w - 58., 50.));
            self.button(
                r.at(r.w - 40., 4., 38., 42.),
                "×",
                Action::ClearNotice(n.id),
                false,
            );
            y += 56.;
        }
    }
    pub fn notice_history(&mut self) {
        let entries = &self.app.notices.entries;
        if entries.is_empty() {
            return;
        }
        if self.selector("notices", "Notifications", &entries.len().to_string()) {
            for n in entries {
                let color = match n.kind {
                    Kind::Success => self.p.ok,
                    Kind::Error => self.p.danger,
                    Kind::Request => self.p.gold,
                };
                if n.count > 1 {
                    self.paragraph(&format!("×{}  {}", n.count, n.text), color);
                } else {
                    self.paragraph(&n.text, color);
                }
            }
            self.group([("Clear history", Action::ClearNotices, false)]);
        }
    }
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
        list.push(i.to_string(), Kind::Error, now);
    }
    assert_eq!(list.entries.len(), 50);
    assert_eq!(list.entries.back().unwrap().text, "20");
    list.requests(2);
    list.requests(0);
    assert!(list.entries.iter().all(|n| n.kind != Kind::Request));
}
