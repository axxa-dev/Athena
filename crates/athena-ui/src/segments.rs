//! A choice among a few options laid side by side, the chosen one wrapped in the accent as if by a living slime: when another
//! is chosen, the slime lets go of the first in pieces, drips into one trembling drop between them, then reaches over the new
//! one and wraps it with a soft recoil. Taken from Peersus, where it serves the settings pages; here it is used for the
//! short choices of the access page.
//!
//! It costs nothing while idle: the slime is drawn once where it rests and moves only for the [`FLOW_MS`] after a change.
//! With reduced motion it is simply on the chosen option.
use freya::animation::*;
use freya::engine::prelude::{
    Canvas, Color as SkColor, Paint, PaintStyle, RRect, Rect as SkRect, SaveLayerRec,
    color_filters, image_filters,
};
use freya::prelude::*;

use crate::theme::Palette;

/// How long the slime takes to leave one option and wrap another, in milliseconds.
pub const FLOW_MS: u64 = 1150;

/// Until this share of the move the slime drains out of the option it leaves.
const DRAINED: f32 = 0.45;
/// From [`DRAINED`] to this share it is one drop between the two options; after it, it wraps the new one.
const GATHERED: f32 = 0.55;
/// The drops riding on the slime's body: the goo filter melts them into it, and draws the threads where they pull away.
const DROPS: usize = 12;
/// The space between the control's edge and its options, which stand side by side from it.
const PAD: f32 = 4.;

/// An option's place inside the control, in the control's own logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Span {
    pub(crate) left: f32,
    pub(crate) right: f32,
    pub(crate) top: f32,
    pub(crate) height: f32,
}

/// Where the option at `index` stands inside the control, from how large each option was laid out: its place is the padding and
/// the widths before it. `None` until it and every option before it have been laid out.
fn span_of(sizes: &[Option<(f32, f32)>], index: usize) -> Option<Span> {
    let (width, height) = sizes.get(index).copied().flatten()?;
    let before = sizes[..index]
        .iter()
        .try_fold(0., |sum, size| size.map(|(width, _)| sum + width))?;
    let left = PAD + before;
    Some(Span {
        left,
        right: left + width,
        top: PAD,
        height,
    })
}

#[derive(PartialEq)]
pub struct Segments {
    /// Each option: the id it is chosen by and its words.
    pub options: Vec<(String, String)>,
    pub chosen: String,
    pub enabled: bool,
    /// Stretched over the width it is given, every option as wide as the others (a phone); otherwise as wide as its words.
    pub fill: bool,
    /// The slime's colour, the person's accent when `None`; the words on it turn dark on a light slime.
    pub ink: Option<(u8, u8, u8)>,
    pub palette: Palette,
    pub reduced_motion: bool,
    /// Called with the id of the option pressed, only when it is not the one chosen.
    pub on_select: EventHandler<String>,
}

impl Component for Segments {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let count = self.options.len();
        let index_of = |id: &str| self.options.iter().position(|(option, _)| option == id);
        let chosen = index_of(&self.chosen).unwrap_or(0);

        // Which option the slime last rested on and which it rests on now, by id: a list the extension reorders or shortens
        // moves nothing unless the chosen option itself changed.
        let mut resting = use_state(|| self.chosen.clone());
        let mut leaving = use_state(|| self.chosen.clone());
        let animation = use_animation_with_dependencies(
            &(self.chosen.clone(), self.reduced_motion),
            move |conf, (chosen, reduced)| {
                let moved = *resting.peek() != *chosen;
                if moved {
                    leaving.set(resting.peek().clone());
                    resting.set(chosen.clone());
                }
                conf.on_creation(OnCreation::Finish);
                conf.on_change(if moved && !reduced {
                    OnChange::Rerun
                } else {
                    OnChange::Finish
                });
                AnimNum::new(0., 1.)
                    .time(FLOW_MS)
                    .function(Function::Linear)
            },
        );
        let progress: f32 = animation.get().value();
        // The option it leaves, where it still is in the list; gone, the slime simply rests on the chosen one.
        let from = index_of(&leaving.read()).unwrap_or(chosen);
        let moving = from != chosen && progress < 1.;

        // Each option says how large it was laid out, and the slime is drawn from those sizes alone. A scroll moves the page and
        // changes no size, so it renders nothing here and the slime stays on its option. Drawn from the options' places in the
        // window, which change at every frame of a scroll and are heard a frame late, it trailed its option by a frame.
        let mut sizes = use_state(Vec::<Option<(f32, f32)>>::new);
        let laid: Vec<Option<(f32, f32)>> = sizes.read().clone();

        let accent = self.ink.unwrap_or(palette.accent);
        let on_slime = on_accent(accent);
        let raised = palette.raised;
        let mut options = rect().horizontal();
        if self.fill {
            options = options.width(Size::fill()).content(Content::flex());
        }
        for (index, (id, words)) in self.options.iter().enumerate() {
            let lit = if moving {
                (index == from && progress < DRAINED * 0.55)
                    || (index == chosen && progress > GATHERED + (1. - GATHERED) * 0.4)
            } else {
                index == chosen
            };
            let ink = if !self.enabled {
                palette.border
            } else if lit {
                on_slime
            } else {
                palette.muted
            };
            let pressable = self.enabled && index != chosen && !moving;
            let (select, id) = (self.on_select.clone(), id.clone());
            options = options.child(SegmentOption {
                words: words.clone(),
                ink,
                chosen: index == chosen,
                enabled: self.enabled,
                fill: self.fill,
                dense: count > 3,
                palette,
                // While the slime flows, a press waits for it to land: a second change mid-way would snap it back to its start.
                on_press: pressable.then(|| EventHandler::new(move |()| select.call(id.clone()))),
                on_laid: EventHandler::new(move |size: (f32, f32)| {
                    let mut now = sizes.peek().clone();
                    now.resize(count, None);
                    now[index] = Some(size);
                    sizes.set_if_modified(now);
                }),
            });
        }

        let mut control = rect()
            .padding(PAD)
            .corner_radius(14.)
            .border(
                Border::new()
                    .fill(palette.border)
                    .width(1.)
                    .alignment(BorderAlignment::Inner),
            )
            .background(RenderCallback::new(move |context| {
                let RenderTarget::Background { canvas, .. } = &context.target else {
                    return;
                };
                let (red, green, blue) = raised;
                canvas.draw_color(SkColor::from_rgb(red, green, blue), None);
                let span = |index: usize| span_of(&laid, index);
                let Some(to) = span(chosen) else {
                    return;
                };
                // The option it left may be gone from a list the extension made shorter: it then simply rests on the new one.
                let start = span(from).unwrap_or(to);
                let (red, green, blue) = accent;
                paint_slime(
                    canvas,
                    start,
                    to,
                    if moving { progress } else { 1. },
                    SkColor::from_rgb(red, green, blue),
                );
            }))
            .child(options);
        if self.fill {
            control = control.width(Size::fill());
        }
        control
    }
}

/// What a [`Segments`] chooses between, changing with its slime and not before it: what was shown slides away and fades while
/// the slime drains out of its option, nothing is shown while the slime is one drop between the two, and the new choice comes
/// in from the side the slime went to as it wraps its option. With reduced motion it simply changes.
pub struct Follow {
    /// The ids of the switch's options in their order: the side the new choice comes from is the side its option stands on.
    pub options: Vec<String>,
    pub chosen: String,
    pub reduced_motion: bool,
    /// Draws the content of an option, by its id.
    pub content: std::rc::Rc<dyn Fn(&str) -> Element>,
    /// The clock of the switch it follows.
    pub pace: Pace,
}

/// When content that follows a switch changes: how long the switch's move takes, by which share of it the old content is
/// gone, and from which share the new one comes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub ms: u64,
    pub gone: f32,
    pub back: f32,
}

impl Pace {
    /// A [`Segments`]: gone while its slime drains, back as it wraps the new option.
    pub const SEGMENTS: Pace = Pace {
        ms: FLOW_MS,
        gone: DRAINED,
        back: GATHERED,
    };
}

impl PartialEq for Follow {
    /// Drawn again whenever what is above it is: its content is drawn by a closure that has just been made.
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

/// How far the content slides as it goes or comes, in logical pixels.
const FOLLOW_SHIFT: f32 = 28.;

impl Component for Follow {
    fn render(&self) -> impl IntoElement {
        // The same clock as the switch's own slime, started by the same change.
        let mut resting = use_state(|| self.chosen.clone());
        let mut leaving = use_state(|| self.chosen.clone());
        let pace = self.pace;
        let animation = use_animation_with_dependencies(
            &(self.chosen.clone(), self.reduced_motion),
            move |conf, (chosen, reduced)| {
                let moved = *resting.peek() != *chosen;
                if moved {
                    leaving.set(resting.peek().clone());
                    resting.set(chosen.clone());
                }
                conf.on_creation(OnCreation::Finish);
                conf.on_change(if moved && !reduced {
                    OnChange::Rerun
                } else {
                    OnChange::Finish
                });
                AnimNum::new(0., 1.)
                    .time(pace.ms)
                    .function(Function::Linear)
            },
        );
        let progress: f32 = animation.get().value();
        let left = leaving.read().clone();
        let (shown, opacity, shift) =
            follow_frame(&self.options, &left, &self.chosen, progress, pace);
        rect()
            .width(Size::fill())
            .opacity(opacity)
            .offset_x(shift * FOLLOW_SHIFT)
            .child((self.content)(shown))
    }
}

/// Which option's content is shown `progress` into the slime's move from `left` to `chosen`, how opaque, and how far aside it
/// stands (in [`FOLLOW_SHIFT`]s; negative is to the left).
fn follow_frame<'a>(
    options: &[String],
    left: &'a str,
    chosen: &'a str,
    progress: f32,
    pace: Pace,
) -> (&'a str, f32, f32) {
    let at = |id: &str| options.iter().position(|option| option == id);
    if left == chosen || progress >= 1. {
        return (chosen, 1., 0.);
    }
    // Choosing an option further right moves the content to the left, as a page does under the finger.
    let towards = match (at(left), at(chosen)) {
        (Some(from), Some(to)) if to < from => 1.,
        _ => -1.,
    };
    if progress < pace.back {
        let gone = (progress / pace.gone).min(1.);
        let eased = gone * gone;
        (left, 1. - gone, towards * eased)
    } else {
        let come = ((progress - pace.back) / (1. - pace.back) * 1.6).min(1.);
        let eased = 1. - (1. - come) * (1. - come);
        (chosen, eased, -towards * (1. - eased))
    }
}

/// The colour of what is written on `accent`: dark on a light accent, white on a dark one.
pub(crate) fn on_accent(rgb: (u8, u8, u8)) -> (u8, u8, u8) {
    let light = crate::theme::luminance(rgb);
    if light >= 0.217 {
        (24, 24, 24)
    } else if light > 0.18 {
        (0, 0, 0)
    } else {
        (255, 255, 255)
    }
}

pub(crate) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(crate) fn in_out(t: f32) -> f32 {
    if t < 0.5 {
        4. * t * t * t
    } else {
        1. - (-2. * t + 2.).powi(3) / 2.
    }
}

/// Past 1 and back: the recoil of something soft landing.
pub(crate) fn elastic(t: f32) -> f32 {
    if t <= 0. || t >= 1. {
        return t.clamp(0., 1.);
    }
    2f32.powf(-9. * t) * ((t * 8. - 0.75) * std::f32::consts::TAU / 3.2).sin() + 1.
}

/// The slime at `t` (0 to 1) of its move from `from` to `to`; at 1, or when the two are the same, resting on `to`.
pub(crate) fn paint_slime(canvas: &Canvas, from: Span, to: Span, t: f32, accent: SkColor) {
    use std::f32::consts::PI;
    // The goo: a blur, then every pixel either solid or empty by its blurred opacity, so that shapes near each other melt into
    // one and pull threads between them as they part. A soft glow of the accent sits under it.
    let threshold = color_filters::matrix_row_major(
        &[
            1., 0., 0., 0., 0., //
            0., 1., 0., 0., 0., //
            0., 0., 1., 0., 0., //
            0., 0., 0., 20., -8.,
        ],
        None,
    );
    let goo = image_filters::color_filter(
        threshold,
        image_filters::blur((4.5, 4.5), None, None, None),
        None,
    );
    let glow = goo.and_then(|goo| {
        image_filters::drop_shadow(
            (0., 0.),
            (5., 5.),
            accent.with_a(110),
            None,
            Some(goo),
            None,
        )
    });
    let mut layer = Paint::default();
    layer.set_image_filter(glow);
    canvas.save_layer(&SaveLayerRec::default().paint(&layer));

    let mut ink = Paint::default();
    ink.set_anti_alias(true);
    ink.set_style(PaintStyle::Fill);
    ink.set_color(accent);
    let bar = |left: f32, right: f32, middle: f32, height: f32| {
        let width = (right - left).max(0.);
        let radius = 10f32.min(height / 2.).min(width / 2.);
        canvas.draw_rrect(
            RRect::new_rect_xy(
                SkRect::from_xywh(left, middle - height / 2., width, height),
                radius,
                radius,
            ),
            &ink,
        );
    };
    let drop = |x: f32, y: f32, radius: f32| {
        if radius > 0.3 {
            canvas.draw_circle((x, y), radius, &ink);
        }
    };
    // A drop's place on an option (across, 0 to 1; up and down, 0 to 1) and how late it moves, the same at every frame.
    let drops = (0..DROPS).map(|index| {
        let across = ((index % 6) as f32 + 0.5) / 6.;
        let down = if index < 6 { 0.3 } else { 0.7 };
        let late = ((index * 37) % 11) as f32 / 11.;
        (across, down, late)
    });

    let middle = to.top + to.height / 2.;
    if t >= 1. || from == to {
        bar(to.left + 2., to.right - 2., middle, to.height - 4.);
        for (across, down, _) in drops {
            drop(
                lerp(to.left + 8., to.right - 8., across),
                middle + (down - 0.5) * to.height * 0.5,
                to.height * 0.3,
            );
        }
        canvas.restore();
        return;
    }

    let rightward = to.left > from.left;
    let middle = from.top + from.height / 2.;
    let gap = if rightward {
        (from.right + to.left) / 2.
    } else {
        (from.left + to.right) / 2.
    };
    let core = from.height * 0.34;

    // The body drains toward the gap, the edge far from it first; one drop trembles in the gap; then the body pours over the new
    // option, its far edge thrown first with a recoil and the edge at the gap following.
    if t < DRAINED {
        let p = in_out(t / DRAINED);
        let (far, near) = if rightward {
            (
                lerp(from.left + 2., gap - core, p),
                lerp(from.right - 2., gap + core, p.powi(3)),
            )
        } else {
            (
                lerp(from.right - 2., gap + core, p),
                lerp(from.left + 2., gap - core, p.powi(3)),
            )
        };
        bar(
            far.min(near),
            far.max(near),
            middle,
            lerp(from.height - 4., core * 1.4, p),
        );
    } else if t < GATHERED {
        let p = (t - DRAINED) / (GATHERED - DRAINED);
        drop(gap, middle, core * (1. + 0.18 * (p * PI * 3.).sin()));
    } else {
        let p = (t - GATHERED) / (1. - GATHERED);
        let lead = elastic((p / 0.85).clamp(0., 1.));
        let follow = in_out(((p - 0.12) / 0.88).clamp(0., 1.));
        let (left, right) = if rightward {
            (
                lerp(gap - core, to.left + 2., follow),
                lerp(gap + core, to.right - 2., lead),
            )
        } else {
            (
                lerp(gap - core, to.left + 2., lead),
                lerp(gap + core, to.right - 2., follow),
            )
        };
        let swell = ((lead + follow) / 2.).clamp(0., 1.08);
        bar(
            left.min(right),
            left.max(right),
            middle,
            lerp(core * 1.4, to.height - 4., swell),
        );
    }
    // Each drop leaves at its own moment (those nearest the gap first, so the rest stretch behind like threads), falls into the
    // drop in the gap, then is thrown to its place on the new option and lands soft.
    for (across, down, late) in drops {
        let (start_x, start_y) = (
            lerp(from.left + 8., from.right - 8., across),
            middle + (down - 0.5) * from.height * 0.5,
        );
        let (end_x, end_y) = (
            lerp(to.left + 8., to.right - 8., across),
            middle + (down - 0.5) * to.height * 0.5,
        );
        let (near_from, near_to) = if rightward {
            (across, 1. - across)
        } else {
            (1. - across, across)
        };
        let leave = (1. - near_from) * 0.22 + late * 0.06;
        let arrive = (1. - near_to) * 0.2 + late * 0.06;
        if t < GATHERED {
            let p = in_out(((t - leave) / (DRAINED + 0.04 - leave)).clamp(0., 1.));
            let sway = (p * PI).sin() * (down - 0.5) * from.height * 0.5;
            drop(
                lerp(start_x, gap, p),
                lerp(start_y, middle, p) + sway,
                lerp(from.height * 0.3, core * 0.55, p),
            );
        } else {
            let p = elastic(
                ((t - GATHERED - arrive * (1. - GATHERED)) / ((1. - GATHERED) * (1. - arrive)))
                    .clamp(0., 1.),
            );
            let settled = p.clamp(0., 1.);
            let arc = (settled * PI).sin() * (down - 0.5) * to.height * 0.7;
            drop(
                lerp(gap, end_x, p),
                lerp(middle, end_y, settled) + arc,
                lerp(core * 0.55, to.height * 0.3, settled),
            );
        }
    }
    canvas.restore();
}

/// One option of a [`Segments`]: its words over the slime, focusable and pressed like the toolkit's button (a pointer, or Enter or
/// Space while it holds the keyboard's focus), with a ring while the keyboard is on it.
#[derive(PartialEq)]
struct SegmentOption {
    words: String,
    ink: (u8, u8, u8),
    chosen: bool,
    enabled: bool,
    fill: bool,
    /// Four or more options share the width: smaller words and less padding, so that their names are not cut.
    dense: bool,
    palette: Palette,
    on_press: Option<EventHandler<()>>,
    /// Told how large the option was laid out (width, height), for the slime to be drawn from.
    on_laid: EventHandler<(f32, f32)>,
}

impl Component for SegmentOption {
    fn render(&self) -> impl IntoElement {
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let ringed = focus() == Focus::Keyboard;
        let laid = self.on_laid.clone();
        let mut words = label()
            .text(self.words.clone())
            .color(self.ink)
            .font_size(if self.dense { 13. } else { 15. })
            .max_lines(1)
            .text_overflow(TextOverflow::Ellipsis);
        if self.fill {
            // Its share and no more: words wider than it end in an ellipsis instead of pushing the others off the screen.
            words = words.width(Size::fill()).text_align(TextAlign::Center);
        }
        let mut option = rect()
            .padding((
                10.,
                match (self.fill, self.dense) {
                    (true, true) => 4.,
                    (true, false) => 12.,
                    (false, _) => 24.,
                },
            ))
            .center()
            .corner_radius(10.)
            .a11y_id(a11y_id)
            .a11y_role(AccessibilityRole::RadioButton)
            .a11y_alt(self.words.clone())
            .a11y_enabled(self.enabled)
            .a11y_focusable(self.enabled)
            .on_sized(move |e: Event<SizedEventData>| laid.call((e.area.width(), e.area.height())))
            .child(if self.fill {
                crate::sliding_line::scroll_centred(words)
            } else {
                crate::sliding_line::scroll(words)
            });
        if ringed {
            option = option.border(
                Border::new()
                    .fill(self.palette.text)
                    .width(2.)
                    .alignment(BorderAlignment::Inner),
            );
        }
        if self.fill {
            option = option.width(Size::flex(1.));
        }
        if let Some(press) = self.on_press.clone() {
            option = option.on_press(move |_| {
                a11y_id.request_focus();
                press.call(());
            });
        }
        option
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The content changes with the slime: the old one fades and slides away while the slime drains, none is half-way, and the
    /// new one comes in from the side of its option once the slime wraps it.
    #[test]
    fn the_content_changes_when_the_slime_reaches_the_new_option() {
        let options = ["a".to_owned(), "b".to_owned()];
        assert_eq!(
            follow_frame(&options, "a", "a", 0.3, Pace::SEGMENTS),
            ("a", 1., 0.)
        );
        let (shown, opacity, shift) = follow_frame(&options, "a", "b", 0.2, Pace::SEGMENTS);
        assert_eq!(shown, "a");
        assert!(opacity < 1. && opacity > 0. && shift < 0.);
        assert_eq!(follow_frame(&options, "a", "b", 0.5, Pace::SEGMENTS).1, 0.);
        let (shown, opacity, shift) = follow_frame(&options, "a", "b", 0.7, Pace::SEGMENTS);
        assert_eq!(shown, "b");
        assert!(opacity > 0. && shift > 0.);
        // Going back to the left, the content goes the other way.
        assert!(follow_frame(&options, "b", "a", 0.2, Pace::SEGMENTS).2 > 0.);
        assert_eq!(
            follow_frame(&options, "a", "b", 1., Pace::SEGMENTS),
            ("b", 1., 0.)
        );
    }

    /// The options stand side by side from the control's padding, each as wide as it was laid out; one that is not laid out
    /// yet leaves the options after it without a place, since theirs depends on its width.
    #[test]
    fn an_option_stands_after_the_widths_before_it() {
        let sizes = [Some((80., 40.)), Some((120., 40.)), Some((60., 38.))];
        assert_eq!(
            span_of(&sizes, 0),
            Some(Span {
                left: PAD,
                right: PAD + 80.,
                top: PAD,
                height: 40.
            })
        );
        assert_eq!(
            span_of(&sizes, 2),
            Some(Span {
                left: PAD + 200.,
                right: PAD + 260.,
                top: PAD,
                height: 38.
            })
        );
        assert_eq!(span_of(&sizes, 3), None);
        let waiting = [Some((80., 40.)), None, Some((60., 40.))];
        assert_eq!(span_of(&waiting, 0).map(|span| span.left), Some(PAD));
        assert_eq!(span_of(&waiting, 1), None);
        assert_eq!(span_of(&waiting, 2), None);
    }

    /// The recoil passes its mark and comes back, and the move's ends are exactly its ends.
    #[test]
    fn the_wrap_overshoots_and_settles_on_its_place() {
        assert_eq!(elastic(0.), 0.);
        assert_eq!(elastic(1.), 1.);
        let overshoot = (1..100)
            .map(|step| elastic(step as f32 / 100.))
            .fold(0f32, f32::max);
        assert!(overshoot > 1.02, "{overshoot}");
        assert!((elastic(0.99) - 1.).abs() < 0.01);
        assert_eq!(in_out(0.), 0.);
        assert_eq!(in_out(1.), 1.);
    }
}
