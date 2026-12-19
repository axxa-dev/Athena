//! Native, read-only Linux monitor for an already-running desktop service.
//! Keep the experiment standalone: no Freya, no second daemon, no copied codec.
mod feed;
#[path = "../../../crates/athena-app/src/paths.rs"]
mod paths;
#[path = "../../../crates/athena-desktop/src/ipc/wire.rs"]
mod wire;
use feed::{Feed, Snapshot};
use std::time::Duration;
use xen::{Align, Backend, Element, Event, Key, Label, ListState, Rect, Redraw, Render, Scene};
use xen_kit::{Button, Theme};

const BG: u32 = 0x0b0d0f;
const PANEL: u32 = 0x141618;
const LINE: u32 = 0x2a2c2d;
const GOLD: u32 = 0xf0c785;
const TEXT: u32 = 0xf4f1ea;
const MUTED: u32 = 0xadaeac;
const LIVE: u32 = 0x82d6b7;
fn menu() -> Theme {
    Theme {
        control: PANEL,
        hover: 0x222528,
        pressed: 0x443928,
        focus: GOLD,
        disabled: BG,
        radius: 10.,
        ..Theme::dark()
    }
}
fn current() -> Theme {
    Theme {
        control: 0x29251f,
        hover: 0x373026,
        ..menu()
    }
}
fn primary() -> Theme {
    Theme {
        control: GOLD,
        hover: 0xffdb9c,
        pressed: 0xd9a960,
        focus: TEXT,
        disabled: MUTED,
        radius: 9.,
        ..Theme::dark()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Toggle,
    Page(usize),
    List,
    Retry,
}

type Canvas = Scene<Action>;
const TITLES: [&str; 3] = ["Devices", "Connected", "Computer"];

struct MenuItem {
    page: usize,
    active: bool,
    icons: bool,
}
impl Element<Action> for MenuItem {
    fn paint(self, s: &mut Canvas, r: Rect) {
        let ink = if self.active { GOLD } else { MUTED };
        let style = if self.active { current() } else { menu() };
        let id = Some(Action::Page(self.page));
        let bg = if s.feedback.pressed == id {
            style.pressed
        } else if s.feedback.hovered == id {
            style.hover
        } else {
            style.control
        };
        let icon = r.at(13., 12., 20., 20.);
        match self.page {
            0 => {
                s.quad(icon.at(4., 0., 12., 20.), 3., ink);
                s.quad(icon.at(6., 2., 8., 14.), 1., bg);
            }
            1 => {
                for (i, h) in [5., 12., 18., 9.].into_iter().enumerate() {
                    s.quad(icon.at(i as f32 * 5., 10. - h / 2., 3., h), 1.5, ink);
                }
            }
            _ => {
                s.quad(icon.at(0., 2., 20., 14.), 3., ink);
                s.quad(icon.at(2., 4., 16., 10.), 1., bg);
                s.quad(icon.at(5., 18., 10., 2.), 1., ink);
            }
        }
        if !self.icons {
            Label::new(TITLES[self.page], 15., ink).paint(s, r.at(46., 0., r.w - 48., 44.));
        }
    }
}

#[derive(Default)]
struct Monitor {
    page: usize,
    compact: Option<bool>,
    icons: bool,
    feed: Option<Feed>,
    redraw: Option<Redraw>,
    state: Option<std::io::Result<Snapshot>>,
    marker: xen_kit::motion::Marker,
    lists: [ListState; 2],
}

impl Monitor {
    fn connect(&mut self, redraw: Redraw) {
        self.feed = None;
        self.state = None;
        match Feed::start(redraw) {
            Ok(feed) => self.feed = Some(feed),
            Err(error) => self.state = Some(Err(error)),
        }
    }

    fn menu(&mut self, s: &mut Canvas, r: Rect) {
        s.quad(r, 0., PANEL);
        s.quad(r.at(r.w - 1., 0., 1., r.h), 0., LINE);
        let mark = r.at(10., 10., r.w - 20., 44.);
        let caption = if self.icons {
            "A  ›"
        } else {
            "A T H E N A     ‹"
        };
        let menu = menu();
        let current = current();
        Button::new(
            Action::Toggle,
            Label::new(caption, 17., GOLD).bold().align(Align::Center),
            &menu,
        )
        .paint(s, mark);
        for page in 0..TITLES.len() {
            let item = MenuItem {
                page,
                active: page == self.page,
                icons: self.icons,
            };
            Button::new(
                Action::Page(page),
                item,
                if page == self.page { &current } else { &menu },
            )
            .paint(s, r.at(9., 76. + page as f32 * 50., r.w - 18., 44.));
        }
        // The highlight moves without moving the buttons or their hit regions.
        self.marker.paint(
            s,
            r,
            Rect::new(9., 88. + self.page as f32 * 50., 3., 20.),
            xen_kit::motion::Brush {
                ink: GOLD,
                radius: 1.5,
            },
            &xen_kit::motion::Slime::DEFAULT,
            false,
        );
        if !self.icons {
            Label::new("XEN   /   LIVE VIEW", 11., MUTED).paint(s, r.at(22., r.h - 55., 160., 32.));
        }
    }
}

impl Render for Monitor {
    type Action = Action;
    fn mounted(&mut self, redraw: Redraw) {
        self.redraw = Some(redraw.clone());
        self.connect(redraw);
    }
    fn event(&mut self, action: Action, event: Event) -> bool {
        match event {
            Event::Scroll(by) => {
                return action == Action::List
                    && self
                        .lists
                        .get_mut(self.page)
                        .is_some_and(|list| list.scroll(by));
            }
            Event::Press => (),
            _ => return false,
        }
        match action {
            Action::Toggle => self.compact = Some(!self.icons),
            Action::Page(page) => self.page = page,
            Action::Retry => {
                if let Some(redraw) = self.redraw.clone() {
                    self.connect(redraw);
                }
            }
            Action::List => return false,
        }
        true
    }
    fn render(&mut self, s: &mut Canvas, bounds: Rect) -> Option<Duration> {
        if let Some(next) = self.feed.as_ref().and_then(Feed::take) {
            self.state = Some(next);
        }
        self.icons = self.compact.unwrap_or(bounds.w < 700.);
        let rail = if self.icons { 64. } else { 190. };
        s.quad(bounds, 0., BG);
        self.menu(s, bounds.at(0., 0., rail, bounds.h));
        let r = bounds
            .at(rail, 0., bounds.w - rail, bounds.h)
            .inset(18., 18.);
        Label::new("O V E R V I E W", 11., GOLD).paint(s, r.band(4., 24.));
        Label::new(TITLES[self.page], 36., TEXT)
            .bold()
            .shrink_to_fit(13.)
            .paint(s, r.band(26., 56.));
        let data = match &self.state {
            None => {
                Label::new("Connecting…", 15., MUTED).paint(s, r.band(90., 40.));
                return None;
            }
            Some(Err(_)) => {
                Label::new("Service unavailable", 15., MUTED)
                    .shrink_to_fit(10.)
                    .paint(s, r.band(90., 40.));
                let button = r.at(0., 148., r.w.min(128.), 42.);
                Button::new(
                    Action::Retry,
                    Label::new("Retry", 14., BG).bold().align(Align::Center),
                    &primary(),
                )
                .paint(s, button);
                s.on_key(Key::Enter, Action::Retry);
                return None;
            }
            Some(Ok(data)) => data,
        };
        if self.page == 2 {
            Label::new(&data.name, 20., TEXT)
                .shrink_to_fit(11.)
                .paint(s, r.band(108., 42.));
            Label::new(
                if data.hosting {
                    "Host is on"
                } else {
                    "Host is off"
                },
                15.,
                if data.hosting { LIVE } else { MUTED },
            )
            .paint(s, r.band(156., 30.));
            return None;
        }
        Label::new(&data.summary, 14., MUTED)
            .shrink_to_fit(10.)
            .paint(s, r.band(85., 24.));
        let count = if self.page == 0 {
            data.devices.len()
        } else {
            data.connected.len()
        };
        let list = r.band(130., r.h - 130.);
        if count == 0 {
            Label::new(
                if self.page == 0 {
                    "No devices yet"
                } else {
                    "No active sessions"
                },
                15.,
                MUTED,
            )
            .shrink_to_fit(10.)
            .paint(s, list.band(0., 44.));
        }
        self.lists[self.page].paint(s, list, count, 70., Action::List, |s, index, row| {
            let device = &data.devices[if self.page == 0 {
                index
            } else {
                data.connected[index]
            }];
            let panel = row.inset(0., 3.);
            s.quad(panel, 12., PANEL);
            let ink = if device.connected() { LIVE } else { MUTED };
            s.quad(panel.at(15., 28., 8., 8.), 4., ink);
            let text = panel.at(36., 0., panel.w - 44., panel.h);
            Label::new(&device.name, 16., TEXT)
                .bold()
                .shrink_to_fit(11.)
                .paint(s, text.band(6., 28.));
            Label::new(device.status(), 12., ink).paint(s, text.band(33., 22.));
        });
        None
    }
}

fn main() -> Result<(), String> {
    xen::run("Athena · XEN", Backend::Software, Monitor::default())
}
