//! One line of text that may be wider than the room it is given, taken from Peersus (`sliding_line.rs`).
//!
//! [`scroll`] is every cut line of the interface (a name, a package, a tab's words): cut with an ellipsis while nobody looks at
//! it; while the pointer rests on it, it glides to its end and back, and a wheel scrolls it; a touch glides it once. Nothing is
//! mounted for the glide until then.
//!
//! A glide rests at each end with nothing drawn for it; once the person scrolls or touches the line it stays where they leave it.
//! A line that fits does not move, and nothing moves with reduced motion (the window's [`ReducedMotion`]), while the line is off
//! screen or while its window is not the one in front. Where the line stands at each moment is [`Glide`], which knows no toolkit
//! and is tested on its own.
use std::sync::Arc;

use freya::animation::*;
use freya::prelude::*;

/// Whether the person asked for reduced motion, provided once by the window for lines drawn far from where it is read.
#[derive(Clone, Copy)]
pub(crate) struct ReducedMotion(pub State<bool>);

/// Whether nothing may move, read where the window provides it; nothing is reduced where it does not. Read in a render, it draws
/// that component again when the choice changes.
fn reduced() -> bool {
    try_consume_context::<ReducedMotion>().is_some_and(|reduced| (reduced.0)())
}

/// Whether the window is the one in front: a glide nobody can see is not drawn.
fn in_front() -> bool {
    *Platform::get().current_window().is_app_focused.read()
}

/// How an overflowing line moves when nobody touches it: a rest at the start, a glide to the end, a rest there and a
/// glide back, again and again.
pub(crate) struct Glide;

impl Glide {
    /// How long the line rests at each end, in milliseconds: long enough to read the start, and the end.
    pub const PAUSE_MS: u64 = 1600;
    /// How long a line that is pointed at waits before it first moves, in milliseconds, so that a pointer passing over a list
    /// moves nothing.
    pub const ASKED_MS: u64 = 450;
    /// How fast it glides, in pixels a second: slow enough to read while it moves.
    pub const PX_PER_S: f32 = 32.;
    /// Less than this much overflow, in pixels, is a line that fits.
    pub const FITS: f32 = 0.5;

    /// How long one glide over `overflow` pixels takes, in milliseconds. Never zero.
    pub fn travel_ms(overflow: f32) -> u64 {
        ((overflow.max(0.) / Self::PX_PER_S) * 1000.)
            .round()
            .max(1.) as u64
    }

    /// How much wider the line is than its row, from a scroll view's (content, viewport) bounds; nothing before it is laid out.
    pub fn overflow(bounds: Option<(ScrollSize, ScrollSize)>) -> f32 {
        bounds
            .map(|(content, viewport)| (content.width - viewport.width).max(0.) as f32)
            .unwrap_or(0.)
    }

    /// How far the line is scrolled, in pixels from its start, after `glides` glides, the last of them at `progress` (0 to 1):
    /// the odd ones go to the end, the even ones come back, and between two the line rests where the last one left it.
    pub fn offset(glides: u64, progress: f32, overflow: f32) -> f32 {
        if overflow < Self::FITS || glides == 0 {
            return 0.;
        }
        // Smoothstep: no jolt where a glide meets a rest.
        let t = progress.clamp(0., 1.);
        let eased = t * t * (3. - 2. * t);
        if glides % 2 == 1 {
            overflow * eased
        } else {
            overflow * (1. - eased)
        }
    }

    /// Whether a line asked to glide once has nothing more to show: it has glided to its end and back, or it fits.
    pub fn done(glides: u64, progress: f32, overflow: f32) -> bool {
        overflow < Self::FITS || (glides >= 2 && progress >= 1.)
    }
}

/// One line that may be cut: what is cut can be read by resting the pointer on it, or by touching it. `words` is the label as it
/// would be drawn alone (its colour, size, face, and the width it is given); only its line count and its end are decided here.
pub(crate) fn scroll(words: Label) -> Element {
    Pointed {
        words: Words(words),
        centred: false,
    }
    .into()
}

/// [`scroll`] for a line centred in its room (a tab's words): where it fits, it stays centred while it is pointed at.
pub(crate) fn scroll_centred(words: Label) -> Element {
    Pointed {
        words: Words(words),
        centred: true,
    }
    .into()
}

/// The line as it rests: cut with an ellipsis.
fn cut(words: Label) -> Label {
    words.max_lines(1).text_overflow(TextOverflow::Ellipsis)
}

/// The line as it scrolls: as wide as its words, inside a row that is as wide as the room.
fn free(words: Label) -> Label {
    words
        .max_lines(1)
        .width(Size::auto())
        .max_width(Size::Inner)
        .text_overflow(TextOverflow::Clip)
        // Laid out as wide as its words only with the default alignment (see the toolkit's label): a centred line, as a tab's,
        // would be laid out at the width of its room and so never overflow it.
        .text_align(TextAlign::default())
}

/// A label that can be compared, so that a line is drawn again only when its words or their look change.
#[derive(Clone)]
struct Words(Label);

impl PartialEq for Words {
    fn eq(&self, other: &Self) -> bool {
        Element::from(self.0.clone()) == Element::from(other.0.clone())
    }
}

/// The cut line, and while the pointer is on it, the same box holding the whole line, which glides. Where nothing may move, a
/// finger, which has no wheel, is shown all of it still, wrapped in its own box, for as long as it holds it.
#[derive(PartialEq)]
struct Pointed {
    centred: bool,
    words: Words,
}

impl Component for Pointed {
    fn render(&self) -> impl IntoElement {
        // Whether the line is shown whole, and to what: a mouse holds it for as long as it rests on it, a touch for one glide.
        let mut pointed = use_state(|| None::<Asked>);
        // The box the cut line takes, measured as it rests: the whole line is shown in exactly that box, so nothing around it
        // moves when it is pointed at.
        let mut rest = use_state(|| None::<Size2D>);
        // A finger on the line, where nothing may move.
        let mut held = use_state(|| false);
        let reduced = reduced();
        match (pointed(), rest()) {
            (Some(asked), Some(size)) => rect()
                .width(Size::px(size.width))
                .height(Size::px(size.height))
                // A finger's lifting is also the pointer leaving: only a mouse ends the glide by going away.
                .on_pointer_out(move |_| {
                    if asked == Asked::Mouse {
                        pointed.set(None);
                    }
                })
                .child(Glider {
                    words: Words(free(self.words.0.clone())),
                    centred: self.centred,
                    first_rest_ms: Glide::ASKED_MS,
                    // A finger leaves no pointer resting on the line: it is cut again once it is back at its start.
                    once: (asked == Asked::Touch)
                        .then(|| EventHandler::new(move |()| pointed.set(None))),
                })
                .into_element(),
            // Held by a finger where nothing may move: every word, wrapped, until the finger lifts.
            _ if reduced && held() => self
                .words
                .0
                .clone()
                .max_lines(None)
                .on_capture_global_pointer_up(move |_| held.set_if_modified(false))
                .into_element(),
            _ => cut(self.words.0.clone())
                .on_sized(move |e: Event<SizedEventData>| rest.set_if_modified(Some(e.area.size)))
                .on_pointer_over(move |e: Event<PointerEventData>| match &*e {
                    PointerEventData::Mouse(_) => pointed.set_if_modified(Some(Asked::Mouse)),
                    PointerEventData::Touch(_) if !reduced => {
                        pointed.set_if_modified(Some(Asked::Touch))
                    }
                    PointerEventData::Touch(_) => held.set_if_modified(true),
                })
                .into_element(),
        }
    }
}

/// What asked for a cut line to be shown whole.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Mouse,
    Touch,
}

/// One line of text in a row as wide as its parent, scrolled inside the row when it does not fit, and gliding while nobody holds it.
#[derive(PartialEq)]
struct Glider {
    words: Words,
    first_rest_ms: u64,
    /// The line was centred in its room: where it fits, it stays centred while it is pointed at instead of jumping to the start.
    centred: bool,
    /// Called once the line has glided to its end and back, or at once when there is nothing to glide: then it glides no more.
    once: Option<EventHandler<()>>,
}

impl Component for Glider {
    fn render(&self) -> impl IntoElement {
        let mut controller = use_scroll_controller(ScrollConfig::default);
        // Once the person has touched or scrolled the line it is theirs: it is not moved again while it is shown.
        let mut held = use_state(|| false);
        let mut visible = use_state(|| false);
        let overflow = Glide::overflow(*controller.bounds.read());
        // Every frame of a glide lays the line out and draws it again, so it runs only where somebody can be watching it, and it
        // rests at each end with nothing drawn for it.
        let moving = !reduced() && visible() && !held() && overflow >= Glide::FITS && in_front();
        let (glides, progress) = use_steps(
            moving,
            self.first_rest_ms,
            Glide::PAUSE_MS,
            Glide::travel_ms(overflow),
        );
        let done = self.once.is_some()
            && controller.bounds.read().is_some()
            && Glide::done(glides, progress, overflow);
        let finished = self.once.clone();
        use_side_effect_with_deps(&done, move |done: &bool| {
            if *done && let Some(finished) = &finished {
                finished.call(());
            }
        });
        let offset = Glide::offset(glides, progress, overflow).round() as i64;
        // The glide is applied as it runs, never while the person holds the line. The scroll view draws what its controller says,
        // so the person's own scrolling and this one move the same thing.
        use_side_effect_with_deps(&offset, move |offset: &i64| {
            if !*held.peek() {
                controller.scroll_to_x(*offset as f64);
            }
        });
        let view = ScrollView::new()
            .scroll_controller(controller)
            .direction(Direction::Horizontal)
            .height(Size::auto())
            .show_scrollbar(false)
            .child(self.words.0.clone());
        // A centred line's view is as wide as its words, up to the room, and centred in it: one that fits stands where it stood,
        // a longer one fills the room and glides. Never a content stretched to the room's width: a scroll view measures that
        // stretch as content wider than itself, and a line that fits would glide.
        let view = if self.centred {
            view.width(Size::auto()).max_width(Size::fill())
        } else {
            view.width(Size::fill())
        };
        rect()
            .width(Size::fill())
            .cross_align(if self.centred {
                Alignment::Center
            } else {
                Alignment::Start
            })
            .on_visible(move |_| visible.set(true))
            .on_hidden(move |_| visible.set(false))
            // Any touch, press or wheel on the line hands it to the person.
            .on_pointer_down(move |_| held.set_if_modified(true))
            .on_wheel(move |_| held.set_if_modified(true))
            .child(view)
    }
}

/// A motion made of short moves with rests between them: `(moves so far, where the move now is, from 0 to 1)`.
///
/// A move lasts `move_ms` and is followed by `rest_ms` in which nothing is drawn for it; the first move waits `first_rest_ms`.
/// While `moving` is false no new move starts and nothing wakes for it; a move already under way ends where it was going.
/// Before the first move it is `(0, 0.)`.
fn use_steps(moving: bool, first_rest_ms: u64, rest_ms: u64, move_ms: u64) -> (u64, f32) {
    let mut moves = use_state(|| 0_u64);
    // Read by the task below when it would start a move; nothing is drawn again for them.
    let mut wanted = use_state(|| moving);
    wanted.set_if_modified(moving);
    let mut timing = use_state(|| (first_rest_ms, rest_ms, move_ms));
    timing.set_if_modified((first_rest_ms, rest_ms, move_ms));
    let wake = use_hook(move || {
        let wake = Arc::new(tokio::sync::Notify::new());
        let woken = wake.clone();
        spawn(async move {
            loop {
                if !*wanted.peek() {
                    woken.notified().await;
                    continue;
                }
                let (first, rest, travel) = *timing.peek();
                let rest = if *moves.peek() == 0 { first } else { rest };
                if after(std::time::Duration::from_millis(rest)).await.is_err() {
                    return;
                }
                if !*wanted.peek() {
                    continue;
                }
                *moves.write() += 1;
                // The move is drawn by the animation below; the next rest starts when it has ended.
                if after(std::time::Duration::from_millis(travel))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        });
        wake
    });
    use_side_effect_with_deps(&moving, move |moving: &bool| {
        if *moving {
            wake.notify_one();
        }
    });
    let count = moves();
    // A new length is taken by the next move: a change of it alone does not start one.
    let animation = use_animation_with_dependencies(&count, move |conf, count| {
        // At rest when first drawn; every new move runs once, from its start.
        if *count > 0 {
            conf.on_change(OnChange::Rerun);
        }
        AnimNum::new(0., 1.)
            .time(move_ms)
            .function(Function::Linear)
    });
    let progress = if count == 0 {
        0.
    } else {
        animation.get().value()
    };
    (count, progress)
}

/// Tell the interface when `after` has passed, once, on the returned channel. The interface's tasks have no timer, so the waiting
/// is on a plain thread of its own, which ends at once when nobody waits on the channel any more.
fn after(after: std::time::Duration) -> tokio::sync::oneshot::Receiver<()> {
    /// Wakes the sleeping thread when the channel says its receiver is gone.
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let (mut sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("deadline".to_owned())
        .spawn(move || {
            let waker = std::task::Waker::from(Arc::new(Unpark(std::thread::current())));
            let mut context = std::task::Context::from_waker(&waker);
            let until = std::time::Instant::now() + after;
            loop {
                // Asked before every sleep: the question is also what leaves the way to be woken with the channel.
                if sender.poll_closed(&mut context).is_ready() {
                    break;
                }
                let left = until.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    let _ = sender.send(());
                    break;
                }
                // A sleep may end early for no reason: the loop asks again and sleeps what is left.
                std::thread::park_timeout(left);
            }
        })
        .ok();
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_fits_never_moves() {
        for glides in [0, 1, 2, 7] {
            for progress in [0., 0.3, 0.6, 1.] {
                assert_eq!(Glide::offset(glides, progress, 0.), 0.);
                assert_eq!(Glide::offset(glides, progress, 0.4), 0.);
            }
        }
    }

    #[test]
    fn an_overflowing_line_rests_glides_out_rests_and_glides_back() {
        let overflow = 96.;
        assert_eq!(Glide::travel_ms(overflow), 3000);
        assert_eq!(Glide::offset(0, 0.8, overflow), 0.);
        assert_eq!(Glide::offset(1, 0., overflow), 0.);
        assert!((Glide::offset(1, 0.5, overflow) - overflow / 2.).abs() < 0.01);
        assert_eq!(Glide::offset(1, 1., overflow), overflow);
        assert_eq!(Glide::offset(2, 0., overflow), overflow);
        assert_eq!(Glide::offset(2, 1., overflow), 0.);
        for glides in 1..=4 {
            for step in 0..=100 {
                let offset = Glide::offset(glides, step as f32 / 100., overflow);
                assert!((0. ..=overflow).contains(&offset), "{offset}");
            }
        }
    }

    #[test]
    fn a_line_asked_once_is_done_back_at_its_start_and_never_before() {
        let overflow = 96.;
        assert!(!Glide::done(0, 0., overflow));
        assert!(!Glide::done(1, 1., overflow));
        assert!(!Glide::done(2, 0.5, overflow));
        assert!(Glide::done(2, 1., overflow));
        assert!(Glide::done(0, 0., 0.2));
    }

    /// Where the line's words stand, by their middle: once as the line rests, then every 50 ms for `frames` frames after the
    /// pointer comes to rest on it. A centred line is laid out as a tab's words are: centred in the whole room.
    fn positions(centred: bool, words: &'static str, room: f32, frames: u32) -> Vec<f32> {
        use freya_testing::prelude::*;
        let app = move || {
            let line = label().text(words).font_size(14.);
            rect().width(Size::px(room)).child(if centred {
                scroll_centred(line.width(Size::fill()).text_align(TextAlign::Center))
            } else {
                scroll(line)
            })
        };
        let mut runner = launch_test(app);
        let x = |runner: &TestingRunner| {
            runner
                .find(|node, _| {
                    (node.text().as_deref() == Some(words)).then(|| node.center().x as f32)
                })
                .unwrap()
        };
        runner.poll_n(std::time::Duration::from_millis(20), 10);
        runner.sync_and_update();
        let mut seen = vec![x(&runner)];
        let at = runner
            .find(|node, _| (node.text().as_deref() == Some(words)).then(|| node.center()))
            .unwrap();
        runner.move_cursor_to(at);
        for _ in 0..frames {
            runner.poll_n(std::time::Duration::from_millis(10), 5);
            runner.sync_and_update();
            seen.push(x(&runner));
        }
        seen
    }

    fn spread(seen: &[f32]) -> f32 {
        let (low, high) = seen
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
        high - low
    }

    #[test]
    fn a_short_line_stands_still_where_it_rested_while_it_is_pointed_at() {
        for centred in [false, true] {
            let seen = positions(centred, "Apps", 200., 80);
            assert!(
                spread(&seen) < 0.5,
                "centred={centred}: the line moved: {seen:?}"
            );
        }
    }

    #[test]
    fn a_long_line_glides_while_it_is_pointed_at() {
        for centred in [false, true] {
            let seen = positions(
                centred,
                "A line of words far too long for the little room it is given",
                100.,
                80,
            );
            assert!(
                spread(&seen) > 20.,
                "centred={centred}: the line did not glide: {seen:?}"
            );
        }
    }
}
