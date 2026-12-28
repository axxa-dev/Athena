//! What the person marks on the screen to copy it, with the mouse or a row at a time with the keys.
use super::*;
use std::{ops::Range, time::Instant};
use xen::{ButtonInput, ButtonPhase, PointerButton, clipboard};

/// A cell, by the number of its row: that stays the same wherever the row goes on the screen or above it.
type Spot = (u64, u16);

/// How often the screen moves while the pointer is held above or below it.
const PULL: Duration = Duration::from_millis(40);

/// What is marked at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Cell,
    Word,
    /// All the rows one line goes over.
    Line,
    Row,
}
#[derive(Debug)]
pub(super) struct Marked {
    by: By,
    /// Where it was begun. That stays in it, whichever way it goes on.
    begun: Range<Spot>,
    cells: Range<Spot>,
    text: String,
}
/// The pointer that marks, while it is held.
#[derive(Clone, Copy)]
pub(super) struct Held {
    by: By,
    point: (f32, f32),
    /// When the screen moves next, if the pointer is beyond it.
    pulls: Option<Instant>,
}

/// What of the screen is around the place `x` cells into this row.
fn around(by: By, s: &vtcore::Screen, row: u64, x: f32) -> Range<Spot> {
    let cols = s.size().1;
    let goes_on = |row: u64| s.numbered_wrapped(row);
    match by {
        By::Cell => {
            let at = (row, x.round().clamp(0., f32::from(cols)) as u16);
            at..at
        }
        By::Word => {
            let at = (row, (x.max(0.) as u16).min(cols - 1));
            let (mut first, mut last) = (at, at);
            let before = |(row, col): Spot| match col {
                0 if row > 0 && goes_on(row - 1) => Some((row - 1, cols - 1)),
                _ => Some((row, col.checked_sub(1)?)),
            };
            let after = |(row, col): Spot| {
                let next = (col + 1 < cols).then_some((row, col + 1));
                next.or_else(|| goes_on(row).then_some((row + 1, 0)))
            };
            if in_word(s, at) {
                while let Some(next) = before(first).filter(|at| in_word(s, *at)) {
                    first = next;
                }
                while let Some(next) = after(last).filter(|at| in_word(s, *at)) {
                    last = next;
                }
            }
            first..(last.0, last.1 + 1)
        }
        By::Line => {
            let (mut first, mut last) = (row, row);
            while first > 0 && goes_on(first - 1) {
                first -= 1;
            }
            while goes_on(last) {
                last += 1;
            }
            (first, 0)..(last, cols)
        }
        By::Row => (row, 0)..(row, cols),
    }
}
/// Whether this cell is in a word: a name, a path or an address is one.
fn in_word(s: &vtcore::Screen, (row, col): Spot) -> bool {
    let Some(cell) = s.numbered_cell(row, col) else {
        return false;
    };
    if cell.is_wide_continuation() {
        return col > 0 && in_word(s, (row, col - 1));
    }
    let first = cell.contents().chars().next();
    first.is_some_and(|c| c.is_alphanumeric() || "-#%&+,./=?@\\_~:".contains(c))
}

impl Display {
    /// Marks from where that was begun to what is at `x` cells into this row.
    fn mark(&mut self, by: By, begun: Option<Range<Spot>>, row: u64, x: f32) {
        let s = self.vt.screen();
        let here = around(by, s, row, x);
        let begun = begun.unwrap_or_else(|| here.clone());
        let mut cells = begun.start.min(here.start)..begun.end.max(here.end);
        if !cells.is_empty() {
            // A wide letter is in it as a whole.
            let half = |(row, col): Spot| {
                let cell = s.numbered_cell(row, col);
                u16::from(cell.is_some_and(vtcore::Cell::is_wide_continuation))
            };
            cells.start.1 -= half(cells.start);
            cells.end.1 += half(cells.end);
        }
        self.marked = Some(Marked {
            by,
            begun,
            text: s.text_between(cells.start, cells.end),
            cells,
        });
    }

    /// Marks up to where the pointer is, or to the nearest place on the screen.
    fn mark_to(&mut self, held: Held, begun: Option<Range<Spot>>, place: Place) {
        let s = self.vt.screen();
        let rows = f32::from(s.size().0 - 1);
        let down = (held.point.1 - place.area.y) / place.h + f32::from(place.shift);
        let row = s.top_row() + down.clamp(0., rows) as u64;
        self.mark(held.by, begun, row, (held.point.0 - place.area.x) / place.w);
    }

    /// Something was written, or the size is another: where something else stands now, nothing is marked.
    pub(super) fn keep_mark(&mut self) {
        let s = self.vt.screen();
        let stands = |one: &Marked| s.text_between(one.cells.start, one.cells.end) == one.text;
        if !self.marked.as_ref().is_none_or(stands) {
            self.marked = None;
        }
    }

    /// What is marked, if that is anything.
    pub(super) fn marked(&self) -> Option<&str> {
        let marked = self.marked.as_ref()?;
        (!marked.text.is_empty()).then_some(&marked.text)
    }

    /// The columns that are marked in this row of the view.
    pub(super) fn marked_in(&self, row: u16) -> Range<u16> {
        let s = self.vt.screen();
        let row = s.top_row() + u64::from(row);
        match &self.marked {
            Some(Marked { cells, text, .. })
                if !text.is_empty() && (cells.start.0..=cells.end.0).contains(&row) =>
            {
                let of = |spot: Spot, or| if spot.0 == row { spot.1 } else { or };
                of(cells.start, 0)..of(cells.end, s.size().1)
            }
            _ => 0..0,
        }
    }

    /// Marks one row more or less, from where the cursor is.
    pub(super) fn mark_row(&mut self, up: bool) {
        let s = self.vt.screen();
        let (top, last) = (s.top_row(), u64::from(s.size().0 - 1));
        let (begun, at) = match &self.marked {
            Some(one) if one.by == By::Row && one.cells.start < one.begun.start => {
                (one.begun.clone(), one.cells.start.0)
            }
            Some(one) if one.by == By::Row => (one.begun.clone(), one.cells.end.0),
            _ => {
                let row = top + u64::from(s.cursor_position().0);
                (around(By::Row, s, row, 0.), row)
            }
        };
        let to = if up { at.saturating_sub(1) } else { at + 1 };
        self.mark(By::Row, Some(begun), to.clamp(top, top + last), 0.);
    }

    /// Goes on marking while the pointer is held above or below the screen, which moves along. Returns when it is to be
    /// asked again.
    pub(super) fn pull(&mut self, place: Place, now: Instant) -> Option<Duration> {
        let mut held = self.held?;
        let above = place.area.y - held.point.1;
        let beyond = above.max(-above - place.area.h);
        if beyond <= 0. {
            return None;
        }
        if let Some(wait) = held.pulls.and_then(|at| at.checked_duration_since(now))
            && !wait.is_zero()
        {
            return Some(wait);
        }
        let screen = self.vt.screen_mut();
        let old = screen.scrollback();
        let rows = (beyond / place.h).ceil().clamp(1., 10.) as usize;
        let to = if above > 0. {
            old + rows
        } else {
            old.saturating_sub(rows)
        };
        screen.set_scrollback(to);
        if screen.scrollback() == old {
            return None;
        }
        held.pulls = Some(now + PULL);
        self.held = Some(held);
        let begun = self.marked.take().map(|one| one.begun);
        self.mark_to(held, begun, place);
        Some(PULL)
    }
}

impl Live {
    /// A button of the mouse or of a pen on the screen. Returns whether it is meant for that.
    pub fn button(&mut self, input: &ButtonInput) -> bool {
        let place = self.place.get();
        let mut d = self.screen.lock().unwrap_or_else(|e| e.into_inner());
        match (input.button, input.phase) {
            (PointerButton::Primary, ButtonPhase::Down) => {
                let before = d.marked.take().filter(|_| input.modifiers.shift());
                let by = match (&before, input.count % 3) {
                    (Some(one), _) if one.by != By::Row => one.by,
                    (_, 1) => By::Cell,
                    (_, 2) => By::Word,
                    _ => By::Line,
                };
                let held = Held {
                    by,
                    point: input.point,
                    pulls: None,
                };
                d.held = Some(held);
                d.mark_to(held, before.map(|one| one.begun), place);
            }
            (PointerButton::Primary, ButtonPhase::Move) => {
                let Some(mut held) = d.held else {
                    return false;
                };
                held.point = input.point;
                d.held = Some(held);
                let begun = d.marked.take().map(|one| one.begun);
                d.mark_to(held, begun, place);
            }
            (PointerButton::Primary, phase) => {
                d.held = None;
                if phase == ButtonPhase::Up
                    && let Some(text) = d.marked().map(str::to_owned)
                    && clipboard::has_primary()
                {
                    drop(d);
                    clipboard::write_primary(&text);
                }
            }
            (PointerButton::Middle, ButtonPhase::Down) if clipboard::has_primary() => {
                drop(d);
                self.asks = Some(xen::WindowCommand::PastePrimary);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xen::Modifiers;

    /// A screen whose cells are ten wide and twenty high.
    fn screen(rows: u16, cols: u16, says: &str) -> (Live, crate::desktop::TerminalIo) {
        let (live, io) = Live::new(None, (rows, cols));
        let area = Rect::new(0., 0., f32::from(cols) * 10., f32::from(rows) * 20.);
        live.place.set(Place {
            area,
            w: 10.,
            h: 20.,
            shift: 0,
        });
        (io.output)(says.as_bytes());
        (live, io)
    }
    fn mouse(live: &mut Live, phase: ButtonPhase, count: u8, point: (f32, f32)) {
        assert!(live.button(&ButtonInput {
            button: PointerButton::Primary,
            phase,
            point,
            modifiers: Modifiers::default(),
            count,
        }));
    }
    fn marked(live: &Live) -> Option<String> {
        live.display().marked().map(str::to_owned)
    }

    #[test]
    fn a_press_marks_nothing_two_a_word_and_three_a_line_over_all_its_rows() {
        // The path goes on in the next row, and so does the line.
        let says = "see /usr/lib-1/some.so: 界界 ok\r\nnext";
        let (mut live, _io) = screen(6, 12, says);
        let mut at = |count, x, y| {
            mouse(&mut live, ButtonPhase::Down, count, (x, y));
            mouse(&mut live, ButtonPhase::Up, count, (x, y));
            marked(&live)
        };
        assert_eq!(at(1, 65., 10.), None);
        let path = Some("/usr/lib-1/some.so:".to_owned());
        assert_eq!(at(2, 65., 10.), path);
        assert_eq!(at(2, 25., 30.), path);
        // The right half of a wide letter is that letter too.
        assert_eq!(at(2, 15., 50.).as_deref(), Some("界界"));
        assert_eq!(
            at(3, 5., 30.).as_deref(),
            Some("see /usr/lib-1/some.so: 界界 ok")
        );
        assert_eq!(at(3, 5., 70.).as_deref(), Some("next"));
        assert_eq!(at(4, 5., 70.), None);
    }

    #[test]
    fn what_lies_between_two_places_is_marked_whichever_way_the_pointer_goes() {
        let (mut live, _io) = screen(4, 12, "one two\r\n\r\nthree 界 x");
        mouse(&mut live, ButtonPhase::Down, 1, (41., 10.));
        mouse(&mut live, ButtonPhase::Move, 1, (31., 50.));
        assert_eq!(marked(&live).as_deref(), Some("two\n\nthr"));
        assert_eq!(live.display().marked_in(0), 4..12);
        assert_eq!(live.display().marked_in(2), 0..3);
        assert!(live.display().marked_in(3).is_empty());
        mouse(&mut live, ButtonPhase::Move, 1, (9., 10.));
        assert_eq!(marked(&live).as_deref(), Some("ne "));
        // To the middle of a wide letter, which is in it whole then.
        mouse(&mut live, ButtonPhase::Down, 1, (52., 50.));
        mouse(&mut live, ButtonPhase::Move, 1, (70., 50.));
        assert_eq!(live.display().marked_in(2), 5..8);
        assert_eq!(marked(&live).as_deref(), Some(" 界"));
        // With Shift it goes on from where it was begun, also after the button was up.
        mouse(&mut live, ButtonPhase::Up, 1, (70., 50.));
        assert!(live.button(&ButtonInput {
            button: PointerButton::Primary,
            phase: ButtonPhase::Down,
            point: (0., 50.),
            modifiers: Modifiers::SHIFT,
            count: 1,
        }));
        assert_eq!(marked(&live).as_deref(), Some("three"));
        live.send(b"x".to_vec()).unwrap();
        assert_eq!(marked(&live), None);
    }

    #[test]
    fn what_is_marked_goes_with_its_text_until_something_else_stands_there() {
        let (mut live, io) = screen(4, 12, "$ make\r\ngood\r\n");
        mouse(&mut live, ButtonPhase::Down, 2, (5., 30.));
        mouse(&mut live, ButtonPhase::Up, 2, (5., 30.));
        assert_eq!(live.display().marked_in(1), 0..4);
        // More than the history keeps in all, a little at a time.
        for line in 0..990 {
            (io.output)(format!("{line}\r\n").as_bytes());
        }
        assert!((0..4).all(|row| live.display().marked_in(row).is_empty()));
        assert_eq!(marked(&live).as_deref(), Some("good"));
        assert!(live.scroll(Scroll::Home));
        assert_eq!(live.display().marked_in(1), 0..4);
        for line in 0..20 {
            (io.output)(format!("{line}\r\n").as_bytes());
        }
        assert_eq!(marked(&live), None, "nobody knows it any more");

        // The last line but one is written anew, first with the same.
        assert!(live.scroll(Scroll::End));
        mouse(&mut live, ButtonPhase::Down, 3, (5., 50.));
        assert_eq!(marked(&live).as_deref(), Some("19"));
        (io.output)(b"\x1b7\x1b[3;1H19\x1b8");
        assert_eq!(marked(&live).as_deref(), Some("19"));
        (io.output)(b"\x1b7\x1b[3;1H20\x1b8");
        assert_eq!(marked(&live), None);
        // The pointer is still held, and goes on marking from where it is.
        mouse(&mut live, ButtonPhase::Move, 3, (15., 50.));
        assert_eq!(marked(&live).as_deref(), Some("20"));
    }

    #[test]
    fn a_pointer_held_beyond_the_screen_goes_on_into_what_went_by() {
        let says: String = (0..30).map(|line| format!("{line}\r\n")).collect();
        let (mut live, _io) = screen(4, 12, &says);
        let (place, now) = (live.place.get(), Instant::now());
        mouse(&mut live, ButtonPhase::Down, 1, (0., 50.));
        assert_eq!(live.display().pull(place, now), None);
        mouse(&mut live, ButtonPhase::Move, 1, (0., -5.));
        assert_eq!(live.display().pull(place, now), Some(PULL));
        assert_eq!(marked(&live).as_deref(), Some("26\n27\n28\n"));
        // A frame for something else does not hurry it.
        let soon = now + PULL / 4;
        assert_eq!(live.display().pull(place, soon), Some(PULL * 3 / 4));
        assert_eq!(live.display().vt.screen().scrollback(), 1);
        // The farther away, the faster, as far as there is anything.
        mouse(&mut live, ButtonPhase::Move, 1, (0., -65.));
        assert_eq!(live.display().pull(place, now + PULL), Some(PULL));
        assert_eq!(live.display().vt.screen().scrollback(), 5);
        for step in 2..10 {
            live.display().pull(place, now + PULL * step);
        }
        assert_eq!(live.display().pull(place, now + PULL * 10), None);
        let all: String = (0..29).map(|line| format!("{line}\n")).collect();
        assert_eq!(marked(&live), Some(all));
        // And back below it.
        mouse(&mut live, ButtonPhase::Move, 1, (0., 500.));
        assert!(live.display().pull(place, now + PULL * 11).is_some());
        mouse(&mut live, ButtonPhase::Up, 1, (0., 500.));
        assert_eq!(live.display().pull(place, now + PULL * 12), None);
    }

    #[test]
    fn the_keys_mark_whole_rows_from_the_cursor() {
        let (live, _io) = screen(4, 12, "one\r\ntwo\r\nthree");
        let step = |up| {
            live.display().mark_row(up);
            marked(&live).unwrap()
        };
        assert_eq!(step(true), "two\nthree");
        assert_eq!(step(true), "one\ntwo\nthree");
        assert_eq!(step(true), "one\ntwo\nthree");
        assert_eq!(step(false), "two\nthree");
        assert_eq!(step(false), "three");
        assert_eq!(step(false), "three\n");
    }
}
