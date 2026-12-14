//! The pages made of cards (Connect and Device), and the person's arranging of them: holding a card lifts it, and it then
//! follows the finger up or down its page and lands where it is let go. While arranging, every card has a bar that moves it
//! to the other page or hides it, hidden cards wait at the foot of their page to be shown again, and the layout can be put
//! back as it was. What is arranged is kept (see `layout.rs`).
use std::{collections::HashMap, rc::Rc, time::Duration};

use freya::{icons::lucide, prelude::*};

use crate::{
    Ctx,
    layout::{CardId, Layout, Page},
    screens,
    theme::tint,
};

/// How long a card is held before it lifts, in milliseconds: longer than a press, short enough not to be a wait.
const HOLD_MS: u64 = 450;
/// A finger that travels further than this before the card lifts is scrolling, not holding, in logical pixels.
const HOLD_SLOP: f64 = 10.;
/// The space between two cards of a page, as `screens::page` lays them.
const GAP: f32 = 14.;

/// A card being moved: which, where the finger was when it last changed place, and where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Drag {
    card: CardId,
    origin: f64,
    now: f64,
}

/// A finger resting on a card, which lifts it if it stays [`HOLD_MS`] without moving away.
pub(crate) struct Press {
    task: TaskHandle,
    x: f64,
    y: f64,
}

fn cancel_hold(mut hold: State<Option<Press>>) {
    if let Some(press) = hold.write().take() {
        press.task.cancel();
    }
}

/// The finger moved, anywhere in the window. Heard once, by the window itself and before anything under it: a card's own
/// handler is not told of every move of the finger that pressed it, and the page's scroll must hear nothing of a moved card.
/// A move away from a resting finger forgets its hold (it is a scroll or a page turn); a lifted card follows the finger and
/// passes its neighbours.
pub(crate) fn follow(ctx: &Ctx, e: &Event<PointerEventData>) {
    let at = e.global_location();
    // Every state is copied out before any is written: a read guard alive across a write of the same state panics.
    let lifted = *ctx.drag.peek();
    let Some(drag) = lifted else {
        let moved = ctx.hold.peek().as_ref().is_some_and(|press| {
            (at.x - press.x).abs() > HOLD_SLOP || (at.y - press.y).abs() > HOLD_SLOP
        });
        if moved {
            cancel_hold(ctx.hold);
        }
        return;
    };
    e.prevent_default();
    let mut moved = Drag { now: at.y, ..drag };
    let layout = ctx.layout.peek().clone();
    let page = layout.page_of(drag.card);
    let order: Vec<CardId> = layout
        .cards(page)
        .iter()
        .copied()
        .filter(|card| !layout.is_hidden(*card))
        .collect();
    let heights: Vec<f32> = {
        let known = ctx.card_heights.peek();
        order
            .iter()
            .map(|card| known.get(card).copied().unwrap_or(0.))
            .collect()
    };
    if let Some(index) = order.iter().position(|card| *card == drag.card)
        && let Some((to, shift)) = step(index, (at.y - drag.origin) as f32, &heights)
        && let Some(place) = layout
            .cards(page)
            .iter()
            .position(|card| *card == order[to])
    {
        let mut next = layout;
        next.place(drag.card, place);
        let mut state = ctx.layout;
        state.set(next);
        moved.origin += f64::from(shift);
    }
    let mut state = ctx.drag;
    state.set(Some(moved));
}

/// The finger let go, anywhere in the window: a resting finger is forgotten, and a lifted card lands where it is, which is
/// kept. Letting go of a lifted card presses nothing under it.
pub(crate) fn let_go(ctx: &Ctx, e: &Event<PointerEventData>) {
    cancel_hold(ctx.hold);
    let lifted = *ctx.drag.peek();
    if lifted.is_some() {
        e.prevent_default();
        let mut drag = ctx.drag;
        drag.set(None);
        let layout = ctx.layout.peek().clone();
        save(ctx, layout);
    }
}

/// What a card shows, or `None` when it has nothing to show now.
fn card_view(ctx: &Ctx, card: CardId) -> Option<Rect> {
    let p = &ctx.palette;
    Some(match card {
        CardId::Service => screens::service_card(ctx),
        CardId::Host => screens::host_card(ctx),
        CardId::Phones => return crate::desktop::phones_card(ctx),
        CardId::Identity => screens::identity_card(ctx),
        CardId::Appearance => screens::appearance_card(ctx),
        CardId::Motion => screens::motion_card(ctx),
        CardId::Background => screens::background_card(ctx),
        CardId::Network => return screens::network_card(ctx),
        CardId::About => screens::about_card(ctx),
        CardId::Risks => screens::risks_card(p),
        CardId::Credits => screens::credits_card(p),
        CardId::Notices => screens::notices_card(p),
    })
}

fn save(ctx: &Ctx, layout: Layout) {
    let line = layout.to_line();
    let mut state = ctx.layout;
    state.set(layout);
    // Only how the window looks: a layout that could not be kept is still shown.
    let _ = ctx.link.0.set_preference(Layout::PREFERENCE, &line);
}

/// Outside the scroll view: the edit actions remain reachable from the last card too.
pub(crate) fn footer(ctx: &Ctx) -> Option<Element> {
    if !*ctx.arranging.read() {
        return None;
    }
    let p = &ctx.palette;
    let arranging = ctx.arranging;
    let reset = ctx.clone();
    Some(
        rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .spacing(8.)
            .child(screens::body(p, "Hold and drag to reorder").width(Size::flex(1.)))
            .child(screens::pill_sized(
                p,
                "Reset",
                screens::Kind::Quiet,
                44.,
                12.,
                move || {
                    save(&reset, Layout::default());
                    reset.say(Ok("The cards are back where they were.".to_owned()));
                },
            ))
            .child(screens::pill_sized(
                p,
                "Done",
                screens::Kind::Primary,
                44.,
                16.,
                move || {
                    let mut arranging = arranging;
                    arranging.set(false);
                },
            ))
            .into(),
    )
}

/// A page of cards: the cards of `page` in the person's order, and, while arranging, the bars and the hidden cards.
pub(crate) fn cards_page(ctx: &Ctx, page: Page) -> Element {
    let p = &ctx.palette;
    let layout = ctx.layout.read().clone();
    let arranging = *ctx.arranging.read();
    let mut screen = screens::page(ctx);
    let shown: Vec<CardId> = layout
        .cards(page)
        .iter()
        .copied()
        .filter(|card| !layout.is_hidden(*card))
        .collect();
    for card in &shown {
        let Some(view) = card_view(ctx, *card) else {
            continue;
        };
        let view = Rc::new(view);
        screen = screen.child(Arrangeable {
            ctx: ctx.clone(),
            card: *card,
            page,
            view: Rc::new(move || (*view).clone().into()),
        });
    }
    if arranging {
        let hidden: Vec<CardId> = layout
            .cards(page)
            .iter()
            .copied()
            .filter(|card| layout.is_hidden(*card))
            .collect();
        if !hidden.is_empty() {
            let mut list = screens::card(p).child(screens::kicker(p, "Hidden"));
            for card in hidden {
                let ctx2 = ctx.clone();
                list = list.child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .cross_align(Alignment::center())
                        .content(Content::flex())
                        .child(
                            label()
                                .text(card.name())
                                .color(p.text)
                                .font_size(15.)
                                .width(Size::flex(1.)),
                        )
                        .child(screens::pill_sized(
                            p,
                            "Show",
                            screens::Kind::Quiet,
                            36.,
                            14.,
                            move || {
                                let mut layout = ctx2.layout.peek().clone();
                                layout.set_hidden(card, false);
                                save(&ctx2, layout);
                            },
                        )),
                );
            }
            screen = screen.child(list);
        }
    }
    screen.into()
}

/// One card that can be held and moved.
struct Arrangeable {
    ctx: Ctx,
    card: CardId,
    page: Page,
    view: Rc<dyn Fn() -> Element>,
}

impl PartialEq for Arrangeable {
    /// Drawn again whenever what is above it is: its card is drawn by a closure that has just been made.
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

/// Where a card dragged `moved` pixels from its place should go among cards of `heights`, starting at `index`: past a
/// neighbour once it has gone over half of it. Returns the new index and how far the finger's origin moves with it.
fn step(index: usize, moved: f32, heights: &[f32]) -> Option<(usize, f32)> {
    if moved > 0. {
        let next = *heights.get(index + 1)?;
        (moved > next / 2.).then_some((index + 1, next + GAP))
    } else {
        let before = *heights.get(index.checked_sub(1)?)?;
        (-moved > before / 2.).then_some((index - 1, -(before + GAP)))
    }
}

impl Component for Arrangeable {
    fn render(&self) -> impl IntoElement {
        let ctx = self.ctx.clone();
        let p = ctx.palette;
        let card = self.card;
        let arranging = *ctx.arranging.read();
        let drag = *ctx.drag.read();
        let lifted = drag.filter(|drag| drag.card == card);

        let heights = ctx.card_heights;
        let pending = ctx.hold;
        let active = ctx.drag;
        let editing = ctx.arranging;
        let mut wrapper = rect()
            .width(Size::fill())
            .spacing(6.)
            .on_sized(move |e: Event<SizedEventData>| {
                let mut heights = heights;
                let height = e.area.height();
                let known = heights.peek().get(&card).copied();
                if known != Some(height) {
                    heights.write().insert(card, height);
                }
            })
            .on_pointer_down(move |e: Event<PointerEventData>| {
                if !e.data().is_primary() || active.peek().is_some() {
                    return;
                }
                let at = e.global_location();
                cancel_hold(pending);
                // A finger held in a text field selects the word under it: that hold is the field's, not the card's.
                if crate::field::took_press(&e) {
                    return;
                }
                let mut pending = pending;
                // A hold has no intermediate frames. Only wake once, and never for a tap or scroll.
                let task = spawn(async move {
                    timer(Duration::from_millis(HOLD_MS)).await;
                    pending.set(None);
                    let mut editing = editing;
                    editing.set_if_modified(true);
                    let mut active = active;
                    active.set(Some(Drag {
                        card,
                        origin: at.y,
                        now: at.y,
                    }));
                });
                pending.set(Some(Press {
                    task,
                    x: at.x,
                    y: at.y,
                }));
            })
            .on_touch_cancel(move |_| cancel_hold(pending));

        if arranging {
            let (to_other, hide) = (ctx.clone(), ctx.clone());
            let other = self.page.other();
            let grip = SvgViewer::new(lucide::grip_vertical())
                .stroke(p.muted)
                .width(Size::px(18.))
                .height(Size::px(18.));
            wrapper = wrapper.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::center())
                    .content(Content::flex())
                    .spacing(8.)
                    .padding((0., 4.))
                    .child(grip)
                    .child(
                        label()
                            .text(card.name())
                            .color(p.text)
                            .font_size(14.)
                            .font_weight(FontWeight::BOLD)
                            .width(Size::flex(1.)),
                    )
                    .child(screens::pill_sized(
                        &p,
                        &format!("To {}", other.name()),
                        screens::Kind::Quiet,
                        34.,
                        13.,
                        move || {
                            let mut layout = to_other.layout.peek().clone();
                            layout.move_to(card, other);
                            save(&to_other, layout);
                            to_other.say(Ok(format!(
                                "{} is now on the {} page.",
                                card.name(),
                                other.name()
                            )));
                        },
                    ))
                    .child(screens::pill_sized(
                        &p,
                        "Hide",
                        screens::Kind::Quiet,
                        34.,
                        13.,
                        move || {
                            let mut layout = hide.layout.peek().clone();
                            layout.set_hidden(card, true);
                            save(&hide, layout);
                        },
                    )),
            );
        }
        let mut body = rect().width(Size::fill()).child((self.view)());
        if let Some(drag) = lifted {
            body =
                body.offset_y((drag.now - drag.origin) as f32)
                    .scale(1.02)
                    .shadow(Shadow::new().blur(18.).spread(2.).color(tint(
                        p.text,
                        p.background,
                        0.25,
                    )))
                    .layer(Layer::Relative(10));
        } else if arranging {
            body = body.opacity(0.92);
        }
        wrapper.child(body)
    }
}

/// The heights the cards were last laid out at, by card.
pub(crate) type Heights = HashMap<CardId, f32>;

#[cfg(test)]
mod tests {
    use super::*;

    /// A dragged card passes a neighbour once it is over half of it, and the finger's origin moves by that neighbour and the
    /// gap, so the card stays under the finger.
    #[test]
    fn a_card_passes_a_neighbour_past_its_half() {
        let heights = [100., 200., 50.];
        assert_eq!(step(1, 20., &heights), None);
        assert_eq!(step(1, 30., &heights), Some((2, 50. + GAP)));
        assert_eq!(step(1, -60., &heights), Some((0, -(100. + GAP))));
        assert_eq!(step(0, -500., &heights), None);
        assert_eq!(step(2, 500., &heights), None);
    }
}
