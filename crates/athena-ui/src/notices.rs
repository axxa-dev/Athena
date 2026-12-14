//! What a press answered with, floating over the page as Peersus's notices do, never pushing the page down: a card at the
//! top on a phone, at the top right under the title bar on a computer (clear of the terminal's line and the rail). Each comes in, stays for a while (a problem longer),
//! fades and is gone by itself; its cross takes it away at once. The same words said again keep the card already shown
//! instead of stacking a copy, and at most [`MOST`] are shown.
use crate::{Notice, theme::Palette};
use freya::{animation::*, prelude::*};
use std::time::Duration;

/// The most cards on show; the oldest go first.
const MOST: usize = 3;
/// How long a card stays, in milliseconds: what was done, and what went wrong.
const DONE_MS: u64 = 3500;
const PROBLEM_MS: u64 = 7000;
/// How long a card takes to come in and to go.
const FADE_MS: u64 = 220;
/// The widest card.
const WIDTH: f32 = 380.;

/// One card on show: its number (for its place), what it says, and how many times it was said (to stay longer when said again).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub id: u64,
    pub notice: Notice,
    pub said: u32,
}

/// Put `notice` on show in `stack`: as a new card, or by keeping the card that says the same.
pub(crate) fn push(stack: &mut Vec<Shown>, next_id: &mut u64, notice: Notice) {
    if let Some(shown) = stack.iter_mut().find(|shown| shown.notice == notice) {
        shown.said += 1;
        return;
    }
    *next_id += 1;
    stack.push(Shown {
        id: *next_id,
        notice,
        said: 0,
    });
    let extra = stack.len().saturating_sub(MOST);
    stack.drain(..extra);
}

/// Where the cards stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    /// At the top, `top` below the window's edge (a phone: clear of its status bar).
    Top(f32),
    /// At the top right, `top` below the window's edge (a computer: under its title bar).
    TopRight(f32),
}

#[derive(PartialEq)]
pub(crate) struct Notices {
    pub palette: Palette,
    pub stack: State<Vec<Shown>>,
    pub place: Place,
    pub reduced_motion: bool,
}

impl Component for Notices {
    fn render(&self) -> impl IntoElement {
        let shown = self.stack.read().clone();
        if shown.is_empty() {
            return rect();
        }
        let mut column = rect()
            .width(Size::fill())
            .max_width(Size::px(WIDTH))
            .spacing(8.);
        for card in shown {
            column = column.child(
                NoticeCard {
                    palette: self.palette,
                    stack: self.stack,
                    shown: card.clone(),
                    reduced_motion: self.reduced_motion,
                    key: DiffKey::None,
                }
                .key(card.id),
            );
        }
        let (position, align) = match self.place {
            Place::Top(top) => (
                Position::new_absolute().top(top).left(0.),
                Alignment::center(),
            ),
            Place::TopRight(top) => (Position::new_absolute().top(top).left(0.), Alignment::end()),
        };
        rect()
            .position(position)
            .layer(Layer::Overlay)
            .width(Size::fill())
            .padding(12.)
            .cross_align(align)
            .child(column)
    }
}

#[derive(PartialEq)]
struct NoticeCard {
    palette: Palette,
    stack: State<Vec<Shown>>,
    shown: Shown,
    reduced_motion: bool,
    key: DiffKey,
}

impl KeyExt for NoticeCard {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for NoticeCard {
    fn render(&self) -> impl IntoElement {
        let p = self.palette;
        let id = self.shown.id;
        let stack = self.stack;
        let mut leaving = use_state(|| false);
        let remove = move || {
            let mut stack = stack;
            let next: Vec<Shown> = stack
                .peek()
                .iter()
                .filter(|shown| shown.id != id)
                .cloned()
                .collect();
            stack.set(next);
        };
        let stay = match self.shown.notice {
            Notice::Done(_) => DONE_MS,
            Notice::Problem(_) => PROBLEM_MS,
        };
        // Said again: the card starts its time over, and the wait for the saying before is ended.
        let said = self.shown.said;
        let mut waiting: State<Option<TaskHandle>> = use_state(|| None);
        use_side_effect_with_deps(&said, move |_| {
            if let Some(task) = waiting.write().take() {
                task.cancel();
            }
            leaving.set(false);
            waiting.set(Some(spawn(async move {
                timer(Duration::from_millis(stay)).await;
                leaving.set(true);
                timer(Duration::from_millis(FADE_MS)).await;
                remove();
            })));
        });
        use_drop(move || {
            if let Some(task) = waiting.write().take() {
                task.cancel();
            }
        });
        let reduced = self.reduced_motion;
        let fade = use_animation_with_dependencies(
            &(*leaving.read(), reduced),
            |conf, (gone, reduced)| {
                conf.on_creation(if *reduced {
                    OnCreation::Finish
                } else {
                    OnCreation::Run
                });
                conf.on_change(if *reduced {
                    OnChange::Finish
                } else {
                    OnChange::Rerun
                });
                let value = AnimNum::new(0., 1.)
                    .time(FADE_MS)
                    .function(Function::Cubic)
                    .ease(Ease::Out);
                if *gone { value.into_reversed() } else { value }
            },
        );
        let shown = fade.get().value();
        let (ink, words) = match &self.shown.notice {
            Notice::Done(words) => (p.accent, words.clone()),
            Notice::Problem(words) => (p.danger, words.clone()),
        };
        // The surface with a third of the card's colour in it, as Peersus's: what went wrong and what was done tell apart at
        // a glance, and the words stay the page's own colour.
        let blend = |tint: u8, surface: u8| ((u16::from(tint) + u16::from(surface) * 2) / 3) as u8;
        let ground = (
            blend(ink.0, p.surface.0),
            blend(ink.1, p.surface.1),
            blend(ink.2, p.surface.2),
        );
        rect()
            .width(Size::fill())
            .opacity(shown)
            .offset_y((shown - 1.) * 12.)
            .padding((10., 14.))
            .corner_radius(12.)
            .background(ground)
            .shadow(Shadow::new().y(4.).blur(16.).color((0, 0, 0, 90)))
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .spacing(8.)
            .a11y_role(AccessibilityRole::Alert)
            .a11y_alt(words.clone())
            .child(
                rect()
                    .width(Size::px(8.))
                    .height(Size::px(8.))
                    .corner_radius(4.)
                    .background(ink),
            )
            .child(
                label()
                    .width(Size::flex(1.))
                    .text(words)
                    .color(p.text)
                    .font_size(13.),
            )
            .child(
                rect()
                    .padding((2., 6.))
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt("Close")
                    .on_press(move |_| remove())
                    .child(label().text("\u{2715}").color(p.muted).font_size(13.)),
            )
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_words_keep_one_card_and_the_oldest_go_first() {
        let (mut stack, mut id) = (Vec::new(), 0);
        push(&mut stack, &mut id, Notice::Done("Saved.".into()));
        push(&mut stack, &mut id, Notice::Done("Saved.".into()));
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0].said, 1);
        for n in 0..5 {
            push(&mut stack, &mut id, Notice::Problem(format!("No {n}.")));
        }
        assert_eq!(stack.len(), MOST);
        assert_eq!(
            stack.last().unwrap().notice,
            Notice::Problem("No 4.".into())
        );
    }
}
