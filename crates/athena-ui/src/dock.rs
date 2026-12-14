//! The pages and the rail under them, as in the Yield relay: the rail follows the finger and the page follows it too.
//!
//! The rail is a drum of three pages and one fixed button beside it. The page in the middle is wide and named; the two beside
//! it are narrow, shrunken and faded. Dragging the rail moves the drum under the finger, and the page above moves with it: the
//! page on show slides away and the next one (or the one before) comes in from the side the finger is pulling towards. Let
//! go past a quarter of the way and it settles on the new page; let go short of it and it goes back. A tap on a narrow slot
//! rolls the drum there the same way. The drum is circular: the page that leaves one side comes back from the other.
//!
//! One pair of numbers says where everything is: which slot is the drum's `base`, and how far the finger has `offset` it from
//! there, in slots. Rolling is only ever changing `base` and then bringing `offset` back to nothing, so the same drawing serves
//! the drag, the tap and the settling. It costs nothing at rest: nothing runs between touches, and the settling is a
//! [`SETTLE_MS`] animation that ends by itself; with reduced motion it lands at once.
use crate::{
    segments::{Span, on_accent, paint_slime},
    theme::{Palette, tint},
};
use freya::engine::prelude::Color as SkColor;
use freya::{animation::*, prelude::*};
use std::rc::Rc;

/// How long the drum and the pages take to settle after the finger lets go or a page is chosen, in milliseconds: slow enough
/// to see the page arrive, quick enough not to wait for it.
pub const SETTLE_MS: u64 = 380;
/// How far the drum must have been pulled, in slots, for a release to roll it on.
const ROLL_AT: f32 = 0.25;
/// The furthest the finger can pull the drum, in slots: one slot is a whole page.
const FARTHEST: f32 = 0.98;
/// A pointer must travel this far sideways before it is a drag and not a press, in logical pixels.
const DRAG_SLOP: f64 = 4.;
/// A press that travelled further than this is the end of a drag and not a tap.
const TAP_SLOP: f64 = 8.;
/// A finger on a page must travel this far sideways, and clearly more sideways than up or down, before it turns the page and
/// is no longer a scroll or a press, in logical pixels.
const PAGE_SLOP: f64 = 14.;
/// How much more sideways than up or down a move on a page must be to turn it.
const PAGE_SIDEWAYS: f64 = 1.6;
/// How near its end, in pixels, a page that is read from its end still counts as there, and follows what is added.
const AT_END: f64 = 24.;
/// How far a slot travels for the whole width of the drum: a slot's step is this share of the drum.
const SLOT_OF_DRUM: f32 = 0.41;
/// How far a pressed slot shrinks.
const PRESSED: f32 = 0.94;
/// The height of the rail's slots, and the icon in them.
const SLOT_HEIGHT: f32 = 56.;
const ICON: f32 = 22.;
/// The space between two slots of the drum.
const SPACING: f32 = 5.;
/// How wide a letter of a name is at the size it is written, and the space between the icon and the name.
const NAME_PER_CHAR: f32 = 7.4;
const NAME_GAP: f32 = 7.;

/// A page the rail can show: its name, and the icon drawn for it.
#[derive(Clone, Copy)]
pub struct NavItem {
    pub name: &'static str,
    pub icon: fn() -> Bytes,
}

/// The three pages of the drum, in drum order, and the one fixed beside it.
#[derive(Clone, Copy)]
pub struct Nav {
    pub drum: [NavItem; 3],
    pub fixed: NavItem,
}

/// The fixed page's index in what the shell is asked to draw: the drum is 0 to 2.
pub const FIXED: usize = 3;

impl Nav {
    fn item(&self, index: usize) -> NavItem {
        if index < 3 {
            self.drum[index]
        } else {
            self.fixed
        }
    }
}

/// Where the drum's slot `index` is when the drum is centred on `centre` (a fraction while it rolls): 0 is the middle, ±1 a
/// neighbour, and the slot that is furthest wraps round to the other side.
pub fn place(index: usize, centre: f32) -> f32 {
    let spread = index as f32 - centre;
    (spread + 1.5).rem_euclid(3.) - 1.5
}

/// What a slot at `position` looks like: how much room it takes, how visible and how large it is, how much of its name shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub weight: f32,
    pub opacity: f32,
    pub name: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

pub fn look(position: f32) -> Look {
    let edge = ((position.abs() - 1.) * 2.).clamp(0., 1.);
    let name = (1. - position.abs()).clamp(0., 1.);
    Look {
        weight: 0.52 + 1.48 * name,
        opacity: 1. - edge,
        name,
        scale_x: 1. - 0.62 * edge,
        scale_y: 1. - 0.28 * edge,
    }
}

/// How far the drum is pulled, in slots, by a pointer that has gone `dx` pixels sideways when a slot's step is `unit` pixels:
/// towards the next page for a pull to the left.
pub fn pulled(dx: f32, unit: f32) -> f32 {
    (dx / unit.max(1.)).clamp(-FARTHEST, FARTHEST)
}

/// What letting go does with a drum pulled `offset` slots: `1` rolls on to the next page, `-1` back to the one before, `0`
/// returns to where it was.
pub fn release(offset: f32) -> i8 {
    if offset <= -ROLL_AT {
        1
    } else if offset >= ROLL_AT {
        -1
    } else {
        0
    }
}

/// The base a roll of `step` pages leads to, and the offset that keeps everything where it is drawn now: the centre of the
/// drum is `base - offset`, and this changes neither it nor the pages, so what remains is bringing the offset to nothing.
pub fn commit(base: usize, offset: f32, step: i8) -> (usize, f32) {
    (
        (base + 3).wrapping_add_signed(isize::from(step)) % 3,
        offset + f32::from(step),
    )
}

/// The page that comes in when the drum is pulled `offset` from `base`: the next for a pull to the left, the one before for
/// a pull to the right.
pub fn neighbour(base: usize, offset: f32) -> usize {
    if offset < 0. {
        (base + 1) % 3
    } else {
        (base + 2) % 3
    }
}

/// The nearest way round the drum from `from` to `to`: `1` towards the next, `-1` towards the one before, `0` when there.
pub fn step_to(from: usize, to: usize) -> i8 {
    match (to + 3 - from) % 3 {
        0 => 0,
        1 => 1,
        _ => -1,
    }
}

/// How wide the middle slot is next to a side one, as weights.
const SIDE_WEIGHT: f32 = 0.52;
const MIDDLE_WEIGHT: f32 = 2.0;

/// Where a slot stands inside a drum `drum` pixels wide when its position is `position`, as in the Yield relay: the middle
/// slot is wide, the two beside it narrow, and a slot between two positions is between their places and their widths. A slot
/// stands where its own position puts it and not after the slots before it, so that one wrapping unseen from one side to the
/// other moves nothing else.
pub(crate) fn slot_span(position: f32, drum: f32) -> Span {
    let free = (drum - 2. * SPACING).max(0.);
    let total = 2. * SIDE_WEIGHT + MIDDLE_WEIGHT;
    let side = free * SIDE_WEIGHT / total;
    let middle = free * MIDDLE_WEIGHT / total;
    let at_left = side / 2.;
    let at_middle = side + SPACING + middle / 2.;
    let at_right = side + SPACING + middle + SPACING + side / 2.;
    let centre = if position < 0. {
        at_left + (position + 1.) * (at_middle - at_left)
    } else {
        at_middle + position * (at_right - at_middle)
    };
    let width = side + (middle - side) * look(position).name;
    Span {
        left: centre - width / 2.,
        right: centre + width / 2.,
        top: 0.,
        height: SLOT_HEIGHT,
    }
}

/// Where the slime is while the drum is away from rest: which slot it leaves, which it reaches, and how far it has got. After
/// a roll (`rolled_from` is the slot left) it goes from that slot to the base; while pulled, and when going back, from the
/// base towards the page the pull brings in. Pulling and letting go roll on with no jump: the pair and the share are the same.
pub fn slime_pair(base: usize, offset: f32, rolled_from: Option<usize>) -> (usize, usize, f32) {
    if offset.abs() < 0.002 {
        return (base, base, 1.);
    }
    match rolled_from {
        Some(old) => (old, base, 1. - offset.abs()),
        None => (base, neighbour(base, offset), offset.abs()),
    }
}

/// How much of `slot` the slime covers, 0 to 1: the slot it leaves is bare once the slime has drained out of it, and the slot it
/// reaches is covered once the slime has poured over it.
pub fn slime_cover(slot: usize, (from, to, t): (usize, usize, f32)) -> f32 {
    if from == to {
        return f32::from(u8::from(slot == from));
    }
    if slot == from {
        (1. - t / 0.45).clamp(0., 1.)
    } else if slot == to {
        ((t - 0.55) / 0.3).clamp(0., 1.)
    } else {
        0.
    }
}

/// Everything that says where the rail and the pages are. Each is a copy of a handle, so every handler holds the whole.
#[derive(Clone, Copy)]
struct Pager {
    /// The slot of the drum that is in the middle when nothing moves.
    base: State<usize>,
    /// The fixed page is the one on show, and the drum rests.
    on_fixed: State<bool>,
    /// What the pages that comes in or goes out is: the one the drum or the fixed button has just left.
    other: State<usize>,
    /// The rail moves with `offset`: a roll of the drum, not a change to or from the fixed page.
    rail_moves: State<bool>,
    /// The settling after a roll (the slime goes from the slot left to the one reached), and not after a drag that went back.
    rolled: State<bool>,
    dragging: State<bool>,
    drag: State<f32>,
    /// Where the settling starts, and a count so that the same place twice still starts it again.
    settle_from: State<(f32, u32)>,
}

impl Pager {
    /// Bring the offset from `from` to nothing.
    fn settle(&self, from: f32) {
        let mut state = self.settle_from;
        let count = state.peek().1.wrapping_add(1);
        state.set((from, count));
    }

    fn roll(&self, step: i8, offset: f32) -> usize {
        let (mut base, mut other, mut rail, mut rolled) =
            (self.base, self.other, self.rail_moves, self.rolled);
        let (next, from) = commit(*base.peek(), offset, step);
        other.set(*base.peek());
        base.set(next);
        rail.set(true);
        rolled.set(true);
        self.settle(from);
        next
    }

    /// A tap on the drum's slot `index`: the page it names, when that is a change.
    fn tap_drum(&self, index: usize) -> Option<usize> {
        let (mut base, mut other, mut fixed, mut rail) =
            (self.base, self.other, self.on_fixed, self.rail_moves);
        if *fixed.peek() {
            other.set(FIXED);
            fixed.set(false);
            base.set(index);
            rail.set(false);
            self.settle(-1.);
            return Some(index);
        }
        // Read first: a guard made in the `match` line below would live to the end of it, and `roll` writes `base`.
        let current = *base.peek();
        match step_to(current, index) {
            0 => None,
            step => Some(self.roll(step, 0.)),
        }
    }

    /// A tap on the fixed button.
    fn tap_fixed(&self) -> Option<usize> {
        let (mut other, mut fixed, mut rail) = (self.other, self.on_fixed, self.rail_moves);
        if *fixed.peek() {
            return None;
        }
        other.set(*self.base.peek());
        fixed.set(true);
        rail.set(false);
        self.settle(1.);
        Some(FIXED)
    }

    /// The pointer has gone far enough sideways to be a drag. Returns the page the drum shows from now on.
    fn begin_drag(&self) -> usize {
        let (mut fixed, mut rail, mut dragging, mut drag, mut rolled) = (
            self.on_fixed,
            self.rail_moves,
            self.dragging,
            self.drag,
            self.rolled,
        );
        fixed.set(false);
        rail.set(true);
        rolled.set(false);
        drag.set(0.);
        dragging.set(true);
        *self.base.peek()
    }

    /// The finger lets go (or the system takes the touch away, which only ever goes back). Returns the page rolled to.
    fn end_drag(&self, cancelled: bool) -> Option<usize> {
        let mut dragging = self.dragging;
        dragging.set(false);
        let offset = *self.drag.peek();
        match if cancelled { 0 } else { release(offset) } {
            0 => {
                // Going back: the page that was coming in goes out the way it came, so it must stay the one drawn.
                let mut other = self.other;
                other.set(neighbour(*self.base.peek(), offset));
                self.settle(offset);
                None
            }
            step => Some(self.roll(step, offset)),
        }
    }
}

/// The pages and the rail. `body` draws the page it is asked for (0 to 2 for the drum, [`FIXED`] for the fixed one).
pub struct Shell {
    pub palette: Palette,
    pub nav: Nav,
    pub body: Rc<dyn Fn(usize) -> Element>,
    /// What stands at the foot of a page, above the rail and outside its scroll, where a thumb reaches it: a page's own switch.
    pub footer: Rc<dyn Fn(usize) -> Option<Element>>,
    /// Whether a page is read from its end, as a terminal is: it opens there and stays there while what it shows grows,
    /// until it is scrolled away from its end; back at its end, it follows again.
    pub follows_end: Rc<dyn Fn(usize) -> bool>,
    /// Something is waiting on this page: a small dot on its icon.
    pub attention: Option<usize>,
    pub reduced_motion: bool,
    /// The page that is shown now, when it changes by a tap or when a drag begins or ends on another.
    pub on_navigate: EventHandler<usize>,
    /// A page asked for from outside the rail: shown as a tap on its slot would, and the request cleared.
    pub go_to: State<Option<usize>>,
}

impl PartialEq for Shell {
    /// A shell is drawn again whenever what is above it is: its pages are drawn by a closure that has just been made.
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl Component for Shell {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let nav = self.nav;
        let reduced = self.reduced_motion;

        let pager = Pager {
            base: use_state(|| 0),
            on_fixed: use_state(|| false),
            other: use_state(|| 0),
            rail_moves: use_state(|| false),
            rolled: use_state(|| false),
            dragging: use_state(|| false),
            drag: use_state(|| 0.0),
            settle_from: use_state(|| (0.0, 0)),
        };
        let mut down = use_state(|| None::<(f64, f64)>);
        // A finger on the page itself: where it went down, and whether it now turns the page.
        let mut page_down = use_state(|| None::<(f64, f64)>);
        let mut page_turning = use_state(|| false);
        let mut moved = use_state(|| 0.0_f64);
        let mut pressed = use_state(|| None::<usize>);
        let mut page_width = use_state(|| Platform::get().current_window().root_size.peek().width);
        let mut drum_width = use_state(|| 300.0_f32);
        // One scroll position for each page, kept here and not in the pages: a page that is not on show is not drawn, and a
        // position kept by the page itself would go with it.
        let scrolls: [ScrollController; 4] =
            std::array::from_fn(|_| use_scroll_controller(ScrollConfig::default));
        for (index, controller) in scrolls.into_iter().enumerate() {
            // Whether the page was followed, and how tall its content and its viewport were, when last looked at.
            let mut seen = use_state(|| (false, None::<(f64, f64)>));
            let follows = (self.follows_end)(index);
            let laid = (*controller.bounds.read())
                .map(|(content, viewport)| (content.height, viewport.height));
            use_side_effect_with_deps(&(follows, laid), move |(follows, laid)| {
                let (followed, before) = *seen.peek();
                seen.set((*follows, *laid));
                if !*follows {
                    return;
                }
                let at_end = match before {
                    // It was at its end when what it shows last changed size: within a few pixels of as far as it went.
                    Some((content, viewport)) if followed => {
                        controller.position().peek().y >= (content - viewport).max(0.) - AT_END
                    }
                    // Not laid out yet, or followed only now (its tab was chosen): it opens at its end.
                    _ => true,
                };
                if at_end {
                    let mut controller = controller;
                    controller.scroll_to(ScrollPosition::End, Direction::Vertical);
                }
            });
        }

        let asked = *self.go_to.read();
        let go_to = self.go_to;
        let on_navigate = self.on_navigate.clone();
        use_side_effect_with_deps(&asked, move |asked| {
            let Some(index) = *asked else { return };
            let mut go_to = go_to;
            go_to.set(None);
            let shown = if index == FIXED {
                pager.tap_fixed()
            } else {
                pager.tap_drum(index)
            };
            if let Some(shown) = shown {
                on_navigate.call(shown);
            }
        });

        let settle = use_animation_with_dependencies(
            &(pager.settle_from.read().to_owned(), reduced),
            move |conf, (from, reduced)| {
                conf.on_creation(OnCreation::Finish);
                conf.on_change(if *reduced {
                    OnChange::Finish
                } else {
                    OnChange::Rerun
                });
                AnimNum::new(from.0, 0.)
                    .time(SETTLE_MS)
                    .function(Function::Cubic)
                    .ease(Ease::Out)
            },
        );
        let settling = settle.is_running();

        let dragging = *pager.dragging.read();
        let offset: f32 = if dragging {
            *pager.drag.read()
        } else {
            settle.get().value()
        };
        let base = *pager.base.read();
        let on_fixed = *pager.on_fixed.read();
        let shown = if on_fixed { FIXED } else { base };
        let width = page_width().max(1.);

        // The pages: the one on show where the finger has put it, and, while it is away from rest, the one that comes in on the
        // side it left. Each keeps its own scroll, because each is found by its name wherever it stands.
        let page = |index: usize, x: f32| {
            let foot = (self.footer)(index).map(|foot| {
                rect()
                    .width(Size::fill())
                    .padding((6., 16., 8., 16.))
                    .child(foot)
            });
            let body = (self.body)(index);
            // End scrolling alone leaves short histories at the top. Give the output at least
            // the viewport's height, but let longer histories grow and scroll normally.
            let body = if (self.follows_end)(index) {
                rect()
                    .width(Size::fill())
                    .min_height(Size::percent(100.))
                    .main_align(Alignment::end())
                    .child(body)
                    .into()
            } else {
                body
            };
            rect()
                .key(nav.item(index).name)
                .position(Position::new_absolute().top(0.).left(0.))
                .width(Size::fill())
                .height(Size::fill())
                .content(Content::flex())
                .offset_x(x)
                // The page is the viewport a focused field is brought into: above the keyboard, which makes it shorter. The toolkit
                // measures how far a page can scroll from the content its scroll view clips, which it reads only for a viewport
                // opted in like this; without it a field under the keyboard was never scrolled to.
                .child(
                    rect()
                        .width(Size::fill())
                        .height(Size::flex(1.))
                        .focus_viewport_insets((0., 0., 0., 0.))
                        .child(
                            ScrollView::new_controlled(scrolls[index])
                                .height(Size::fill())
                                .child(body),
                        ),
                )
                .maybe_child(foot)
        };
        let mut stage = rect()
            .width(Size::fill())
            .height(Size::flex(1.))
            .overflow(Overflow::Clip)
            .on_sized(move |e: Event<SizedEventData>| page_width.set_if_modified(e.area.size.width))
            .child(page(shown, offset * width));
        if offset.abs() > 0.002 {
            let coming = if dragging {
                neighbour(base, offset)
            } else {
                *pager.other.read()
            };
            let x = if offset < 0. {
                (1. + offset) * width
            } else {
                (offset - 1.) * width
            };
            stage = stage.child(page(coming, x));
        }
        // Swiping the page itself turns it, as the rail does. Only a move clearly sideways does: one that goes up or down first
        // is the page's scroll and is left to it. Once the page turns, the scroll and the control under the finger hear nothing
        // more of this touch, so that letting go over a button does not press it.
        let (on_page_drag, on_page_release, on_page_cancel) = (
            self.on_navigate.clone(),
            self.on_navigate.clone(),
            self.on_navigate.clone(),
        );
        let stage = stage
            .on_pointer_down(move |e: Event<PointerEventData>| {
                if *settling.peek() {
                    return;
                }
                let at = e.global_location();
                page_down.set(Some((at.x, at.y)));
            })
            .on_capture_global_pointer_move(move |e: Event<PointerEventData>| {
                let Some((x, y)) = *page_down.peek() else {
                    return;
                };
                let at = e.global_location();
                let (dx, dy) = (at.x - x, at.y - y);
                if !*page_turning.peek() {
                    if dy.abs() > PAGE_SLOP && dy.abs() >= dx.abs() {
                        page_down.set(None);
                        return;
                    }
                    if dx.abs() <= PAGE_SLOP || dx.abs() <= dy.abs() * PAGE_SIDEWAYS {
                        return;
                    }
                    page_turning.set(true);
                    on_page_drag.call(pager.begin_drag());
                }
                e.prevent_default();
                let mut drag = pager.drag;
                drag.set(pulled(dx as f32, width));
            })
            .on_capture_global_pointer_up(move |e: Event<PointerEventData>| {
                if page_down.peek().is_none() {
                    return;
                }
                page_down.set(None);
                if !*page_turning.peek() {
                    return;
                }
                page_turning.set(false);
                e.prevent_default();
                if let Some(page) = pager.end_drag(false) {
                    on_page_release.call(page);
                }
            })
            .on_touch_cancel(move |_| {
                page_down.set(None);
                if *page_turning.peek() {
                    page_turning.set(false);
                    if let Some(page) = pager.end_drag(true) {
                        on_page_cancel.call(page);
                    }
                }
            });

        // The drum, centred where the finger has put it. Each slot stands where its own position puts it, and not after the
        // ones before it: a slot that wraps from one side to the other (unseen, at the far edge) then moves nothing else.
        let rail_offset = if *pager.rail_moves.read() { offset } else { 0. };
        let centre = base as f32 - rail_offset;
        let drum_px = drum_width().max(1.);
        let spans: [Span; 3] = std::array::from_fn(|i| slot_span(place(i, centre), drum_px));
        let pair = slime_pair(
            base,
            rail_offset,
            (*pager.rolled.read()).then(|| *pager.other.read()),
        );
        let accent = palette.accent;
        let on_slime = on_accent(accent);
        let mut slots: Vec<(f32, usize)> = (0..3).map(|i| (place(i, centre), i)).collect();
        // The ones furthest from the middle first, so that the nearest is drawn over the rest.
        slots.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));

        let slime_on = !on_fixed;
        let mut drum = rect()
            .width(Size::flex(4.2))
            .height(Size::px(SLOT_HEIGHT))
            .on_sized(move |e: Event<SizedEventData>| drum_width.set_if_modified(e.area.size.width))
            .background(RenderCallback::new(move |context| {
                let RenderTarget::Background { canvas, .. } = &context.target else {
                    return;
                };
                if !slime_on {
                    return;
                }
                let (a, b, t) = pair;
                let (red, green, blue) = accent;
                paint_slime(
                    canvas,
                    spans[a],
                    spans[b],
                    t,
                    SkColor::from_rgb(red, green, blue),
                );
            }));
        for (position, index) in slots {
            let item = nav.item(index);
            let look = look(position);
            let covered = if on_fixed {
                0.
            } else {
                slime_cover(index, pair)
            };
            let ink = tint(on_slime, palette.muted, covered);
            let shrink = if pressed() == Some(index) && !dragging {
                PRESSED
            } else {
                1.
            };
            let on_navigate = self.on_navigate.clone();
            let span = spans[index];
            // The name opens and closes with the slot: its box is as wide as the name is shown, so that nothing appears all at once.
            let name_width = item.name.chars().count() as f32 * NAME_PER_CHAR * look.name;
            let slot = rect()
                .key(item.name)
                .position(Position::new_absolute().top(0.).left(span.left))
                .width(Size::px(span.right - span.left))
                .height(Size::px(SLOT_HEIGHT))
                .opacity(look.opacity)
                .scale((look.scale_x * shrink, look.scale_y * shrink))
                .overflow(Overflow::Clip)
                .center()
                .horizontal()
                .corner_radius(16.)
                .a11y_role(AccessibilityRole::Tab)
                .a11y_alt(item.name)
                .on_pointer_down(move |_| pressed.set(Some(index)))
                .on_press(move |_| {
                    // A drag that ended here is not a press, and nothing is pressed while the drum is settling.
                    if *moved.peek() > TAP_SLOP || *settling.peek() {
                        return;
                    }
                    if let Some(page) = pager.tap_drum(index) {
                        on_navigate.call(page);
                    }
                })
                .child(icon(
                    item,
                    ink,
                    ICON,
                    (self.attention == Some(index)).then_some(palette.attention),
                    palette.background,
                ))
                .child(
                    rect()
                        .width(Size::px(name_width))
                        .height(Size::px(16.))
                        .margin((0., 0., 0., NAME_GAP * look.name))
                        .overflow(Overflow::Clip)
                        .child(
                            label()
                                .text(item.name)
                                .color(with_alpha(ink, look.name))
                                .font_size(12.)
                                .text_overflow(TextOverflow::Clip)
                                .max_lines(1),
                        ),
                );
            drum = drum.child(slot);
        }

        let unit = drum_width() * SLOT_OF_DRUM;
        let (on_drag, on_release, on_cancel) = (
            self.on_navigate.clone(),
            self.on_navigate.clone(),
            self.on_navigate.clone(),
        );
        let drum = drum
            .on_pointer_down(move |e: Event<PointerEventData>| {
                // A drum that is settling takes no new touch: the finger would be pulling something that is already moving.
                if *settling.peek() {
                    return;
                }
                let at = e.global_location();
                down.set(Some((at.x, at.y)));
                moved.set(0.);
            })
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let Some((x, y)) = *down.peek() else { return };
                let at = e.global_location();
                let (dx, dy) = (at.x - x, at.y - y);
                moved.set(dx.abs());
                if !*pager.dragging.peek() {
                    let sideways = dx.abs() > DRAG_SLOP && dx.abs() > dy.abs() * 1.15;
                    if !sideways {
                        return;
                    }
                    on_drag.call(pager.begin_drag());
                }
                let mut drag = pager.drag;
                drag.set(pulled(dx as f32, unit));
            })
            .on_global_pointer_up(move |_| {
                pressed.set(None);
                if down.peek().is_none() {
                    return;
                }
                down.set(None);
                if *pager.dragging.peek()
                    && let Some(page) = pager.end_drag(false)
                {
                    on_release.call(page);
                }
            })
            .on_touch_cancel(move |_| {
                pressed.set(None);
                down.set(None);
                if *pager.dragging.peek()
                    && let Some(page) = pager.end_drag(true)
                {
                    on_cancel.call(page);
                }
            });

        let on_navigate = self.on_navigate.clone();
        let fixed = nav.fixed;
        let fixed_shrink = if pressed() == Some(FIXED) {
            PRESSED
        } else {
            1.
        };
        let dock = rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .spacing(5.)
            .padding((8., 14., 8., 14.))
            .background(palette.background)
            .border(
                Border::new()
                    .fill(palette.border)
                    .width(BorderWidth {
                        top: 1.,
                        right: 0.,
                        bottom: 0.,
                        left: 0.,
                    })
                    .alignment(BorderAlignment::Inner),
            )
            .child(drum)
            .child(
                rect()
                    .width(Size::px(1.))
                    .height(Size::px(32.))
                    .margin((0., 8., 0., 6.))
                    .background(palette.border),
            )
            .child(
                rect()
                    .width(Size::flex(if on_fixed { 1.22 } else { 0.72 }))
                    .height(Size::px(56.))
                    .center()
                    .horizontal()
                    .spacing(6.)
                    .corner_radius(16.)
                    .scale(fixed_shrink)
                    .background(slot_fill(on_fixed, &palette))
                    .a11y_role(AccessibilityRole::Tab)
                    .a11y_alt(fixed.name)
                    .on_pointer_down(move |_| pressed.set(Some(FIXED)))
                    .on_press(move |_| {
                        if *settling.peek() {
                            return;
                        }
                        if let Some(page) = pager.tap_fixed() {
                            on_navigate.call(page);
                        }
                    })
                    .child(icon(
                        fixed,
                        if on_fixed {
                            on_accent(palette.accent)
                        } else {
                            palette.muted
                        },
                        22.,
                        (self.attention == Some(FIXED)).then_some(palette.attention),
                        palette.background,
                    )),
            );

        rect()
            .width(Size::fill())
            .height(Size::fill())
            .content(Content::flex())
            .child(stage)
            .child(dock)
    }
}

/// A page's icon, with the small dot that says something waits there.
fn icon(
    item: NavItem,
    ink: (u8, u8, u8),
    size: f32,
    dot: Option<(u8, u8, u8)>,
    ground: (u8, u8, u8),
) -> Rect {
    let glyph = SvgViewer::new((item.icon)())
        .stroke(Color::from_rgb(ink.0, ink.1, ink.2))
        .width(Size::px(size))
        .height(Size::px(size));
    let mut holder = rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .child(glyph);
    if let Some(dot) = dot {
        holder = holder.child(
            rect()
                .position(Position::new_absolute().top(-2.).right(-3.))
                .width(Size::px(9.))
                .height(Size::px(9.))
                .corner_radius(5.)
                .background(dot)
                .border(
                    Border::new()
                        .fill(ground)
                        .width(2.)
                        .alignment(BorderAlignment::Outer),
                ),
        );
    }
    holder
}

fn with_alpha((r, g, b): (u8, u8, u8), alpha: f32) -> Color {
    Color::from_argb((alpha.clamp(0., 1.) * 255.) as u8, r, g, b)
}

fn slot_fill(selected: bool, palette: &Palette) -> Color {
    if selected {
        let (r, g, b) = palette.accent;
        Color::from_rgb(r, g, b)
    } else {
        Color::from_argb(0, 0, 0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_rest_the_chosen_slot_is_in_the_middle_and_the_others_flank_it() {
        for centre in 0..3 {
            assert_eq!(place(centre, centre as f32), 0.);
            let others: Vec<f32> = (0..3)
                .filter(|i| *i != centre)
                .map(|i| place(i, centre as f32))
                .collect();
            assert!(others.contains(&-1.) && others.contains(&1.), "{others:?}");
        }
    }

    #[test]
    fn rolling_keeps_the_drum_circular_and_never_shows_the_slot_that_wraps() {
        for step in 0..=20 {
            let centre = step as f32 / 20.;
            let mut positions: Vec<f32> = (0..3).map(|i| place(i, centre)).collect();
            positions.sort_by(f32::total_cmp);
            assert!(
                positions.iter().all(|p| (-1.5..=1.5).contains(p)),
                "{positions:?}"
            );
            // The slot furthest out is invisible, so wrapping it from one side to the other cannot be seen.
            let furthest = positions
                .iter()
                .copied()
                .fold(0., |a: f32, p| if p.abs() > a.abs() { p } else { a });
            if furthest.abs() >= 1.5 - 1e-3 {
                assert!(
                    look(furthest).opacity <= 1e-2,
                    "{furthest} is visible while it wraps"
                );
            }
        }
    }

    #[test]
    fn the_middle_is_wide_and_named_and_the_edges_narrow_shrunk_and_faded() {
        let middle = look(0.);
        let side = look(1.);
        assert!(middle.weight > side.weight * 3.);
        assert_eq!((middle.opacity, middle.name), (1., 1.));
        assert_eq!((middle.scale_x, middle.scale_y), (1., 1.));
        assert_eq!(side.name, 0.);
        let gone = look(1.5);
        assert_eq!(gone.opacity, 0.);
        assert!((gone.scale_x - 0.38).abs() < 1e-6 && (gone.scale_y - 0.72).abs() < 1e-6);
    }

    #[test]
    fn a_pull_goes_where_the_finger_goes_and_never_further_than_one_page() {
        assert_eq!(pulled(-50., 100.), -0.5);
        assert_eq!(pulled(25., 100.), 0.25);
        assert_eq!(pulled(-900., 100.), -FARTHEST);
        assert_eq!(pulled(900., 100.), FARTHEST);
        // A drum that has not been measured yet does not divide by nothing.
        assert!(pulled(10., 0.).is_finite());
    }

    #[test]
    fn letting_go_rolls_on_from_a_quarter_of_the_way_and_not_before() {
        assert_eq!(release(-0.25), 1);
        assert_eq!(release(0.25), -1);
        assert_eq!(release(-0.24), 0);
        assert_eq!(release(0.24), 0);
        assert_eq!(release(0.), 0);
    }

    #[test]
    fn a_roll_changes_where_the_drum_is_based_and_nothing_that_is_drawn() {
        for base in 0..3 {
            for step in [-1_i8, 1] {
                for offset in [-0.9_f32, -0.3, 0., 0.4, 0.97] {
                    let (next, moved) = commit(base, offset, step);
                    let before = base as f32 - offset;
                    let after = next as f32 - moved;
                    // The centre is the same modulo the three slots of the drum, so the rail is where it was.
                    let wrapped = (after - before).rem_euclid(3.);
                    assert!(
                        wrapped < 1e-5 || (3. - wrapped) < 1e-5,
                        "{base} {step} {offset}: {before} became {after}"
                    );
                    assert!(next < 3);
                }
            }
        }
        assert_eq!(commit(2, 0., 1).0, 0);
        assert_eq!(commit(0, 0., -1).0, 2);
    }

    #[test]
    fn the_page_that_comes_in_is_on_the_side_the_finger_pulls_from() {
        // A pull to the left brings the next page in from the right; a pull to the right, the one before from the left.
        assert_eq!(neighbour(0, -0.3), 1);
        assert_eq!(neighbour(2, -0.3), 0);
        assert_eq!(neighbour(0, 0.3), 2);
        assert_eq!(neighbour(1, 0.3), 0);
    }

    #[test]
    fn the_drum_always_takes_the_short_way_round() {
        assert_eq!(step_to(0, 1), 1);
        assert_eq!(step_to(0, 2), -1);
        assert_eq!(step_to(2, 0), 1);
        assert_eq!(step_to(1, 1), 0);
    }

    #[test]
    fn the_slots_stand_apart_by_the_same_gap_wherever_the_drum_is() {
        let drum = 330.;
        for step in 0..=20 {
            let p = -1. + step as f32 / 20.;
            let (this, next) = (slot_span(p, drum), slot_span(p + 1., drum));
            assert!(
                (next.left - this.right - SPACING).abs() < 1e-3,
                "{p}: {this:?} {next:?}"
            );
        }
        // At rest they fill the drum from edge to edge.
        assert!(slot_span(-1., drum).left.abs() < 1e-3);
        assert!((slot_span(1., drum).right - drum).abs() < 1e-3);
    }

    #[test]
    fn a_slot_that_wraps_moves_none_of_the_others() {
        // The slot at the far edge is unseen on either side, and the places of the other two do not depend on it.
        let drum = 330.;
        for centre in [0.49_f32, 0.51, 1.49, 1.51, 2.49, 2.51] {
            let before: Vec<Span> = (0..3)
                .map(|i| slot_span(place(i, centre - 0.02), drum))
                .collect();
            let after: Vec<Span> = (0..3)
                .map(|i| slot_span(place(i, centre + 0.02), drum))
                .collect();
            for i in 0..3 {
                // The slot that wraps is the one at the far edge, which is nearly gone; the others must not move by more than the
                // 0.04 of a slot the two centres are apart.
                let hidden = place(i, centre).abs() > 1.4;
                if !hidden {
                    assert!(
                        (before[i].left - after[i].left).abs() < 12.,
                        "{centre}: slot {i} jumped"
                    );
                }
            }
        }
    }

    #[test]
    fn the_slime_goes_on_from_where_it_was_when_the_finger_lets_go() {
        // Pulled left by 0.4 (towards the next page), the slime is between slot 0 and 1 at 0.4 of the way. Letting go rolls on:
        // the base becomes 1 and the offset 0.6, and the slime goes from the slot left (0) to the one reached (1), still at 0.4.
        let (before_from, before_to, before_t) = slime_pair(0, -0.4, None);
        let (base, offset) = commit(0, -0.4, 1);
        let (from, to, t) = slime_pair(base, offset, Some(0));
        assert_eq!((before_from, before_to), (from, to));
        assert!((before_t - t).abs() < 1e-6);
        // Going back instead keeps the same pair and brings t to nothing.
        assert_eq!(slime_pair(0, -0.1, None), (0, 1, 0.1));
        assert_eq!(slime_pair(2, 0.1, None).1, 1);
        assert_eq!(slime_pair(1, 0., Some(0)), (1, 1, 1.));
    }

    #[test]
    fn the_slime_lights_the_slot_it_covers_and_fades_from_the_one_it_leaves() {
        assert_eq!(slime_cover(1, (1, 1, 1.)), 1.);
        assert_eq!(slime_cover(0, (1, 1, 1.)), 0.);
        assert_eq!(slime_cover(0, (0, 1, 0.)), 1.);
        assert_eq!(slime_cover(0, (0, 1, 0.5)), 0.);
        assert_eq!(slime_cover(1, (0, 1, 0.5)), 0.);
        assert_eq!(slime_cover(1, (0, 1, 0.9)), 1.);
        assert_eq!(slime_cover(2, (0, 1, 0.9)), 0.);
    }

    #[test]
    fn a_drag_that_goes_back_keeps_the_page_that_was_coming_in() {
        // Pulled a little to the left from page 0 the one coming in is 1; going back must still be 1 and not whatever was last.
        assert_eq!(neighbour(0, -0.1), 1);
        // And pulled a little to the right from page 0 it is 2.
        assert_eq!(neighbour(0, 0.1), 2);
    }
}
