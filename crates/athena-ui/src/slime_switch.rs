//! The switch between two lists at the foot of a page, where a thumb reaches it. Its slime rests on one side, the person's
//! choice, around the word shown; the other word stands free on the other side.
//!
//! Choosing the free word (a tap on it, a swipe toward the slime, or an arrow key) plays one move of [`SWITCH_MS`]: a tendril
//! shoots out of the slime, its tip swells and grips the word, and drags it in, slowly at first as if heavy, then fast. The
//! slime keeps its volume: what goes out into the tendril is taken from the far end of the body, which draws back into a
//! lumpy tongue while its far drops are left behind and pulled after it by threads. Inside, the old word comes apart letter
//! by letter, each letter tumbling into a dark bubble that rises and bursts; the slime closes over the new word with a
//! wobble, and the old word is written back by hand where the new one stood. With reduced motion it simply changes.
//!
//! The list behind follows with [`PACE`]: it changes when the slime has closed over the new word.
use std::{cell::RefCell, f32::consts::PI, rc::Rc};

use freya::animation::*;
use freya::engine::prelude::{
    BlurStyle, Canvas, Color as SkColor, Font, FontStyle, MaskFilter, Paint, PaintStyle,
    PathEffect, RRect, Rect as SkRect, SaveLayerRec, Typeface, color_filters, image_filters,
};
use freya::prelude::*;

use crate::{
    segments::{Pace, elastic, in_out, lerp, on_accent},
    theme::{Palette, Rgb},
};

/// How long one move takes, in milliseconds.
pub const SWITCH_MS: u64 = 1700;
/// The list behind: gone by half the move, and back once the slime has closed over the new word.
pub const PACE: Pace = Pace {
    ms: SWITCH_MS,
    gone: 0.5,
    back: 0.6,
};
/// The switch's height, and the space between its edge and the slime.
const HEIGHT: f32 = 58.;
const PAD: f32 = 5.;
const WORD_SIZE: f32 = 17.;
const COUNT_SIZE: f32 = 12.;
/// A finger that travels this far toward the slime chooses the free word, in logical pixels.
const SWIPE: f64 = 24.;

/// The side the slime rests on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Left,
    #[default]
    Right,
}

impl Side {
    pub const ALL: [Side; 2] = [Side::Left, Side::Right];

    /// What is kept on disk.
    pub fn id(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "Left",
            Side::Right => "Right",
        }
    }

    /// The name the side is kept under.
    pub const PREFERENCE: &'static str = "switch_side";

    pub fn from_id(id: &str) -> Option<Side> {
        Side::ALL.into_iter().find(|side| side.id() == id)
    }

    /// `1` when the slime is on the right: the way from the free word into the slime.
    fn inward(self) -> f32 {
        match self {
            Side::Left => -1.,
            Side::Right => 1.,
        }
    }
}

/// One of the two lists: the id it is chosen by, its name, how many it holds and how many of those ask.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchOption {
    pub id: String,
    pub words: String,
    pub count: usize,
    pub asking: usize,
}

#[derive(PartialEq)]
pub struct SlimeSwitch {
    pub options: [SwitchOption; 2],
    pub chosen: String,
    pub side: Side,
    pub palette: Palette,
    pub reduced_motion: bool,
    /// Called with the id of the free word when it is chosen.
    pub on_select: EventHandler<String>,
}

impl Component for SlimeSwitch {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let chosen = self
            .options
            .iter()
            .position(|option| option.id == self.chosen)
            .unwrap_or(0);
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
                    .time(SWITCH_MS)
                    .function(Function::Linear)
            },
        );
        let t: f32 = animation.get().value();
        let moving = *leaving.read() != self.chosen && t < 1.;

        // The typeface is looked for once, in the toolkit's own fonts, the first time the switch is drawn.
        let face = use_hook(|| Rc::new(RefCell::new(None::<Typeface>)));
        let scene = Scene {
            inside: self.options[chosen].clone(),
            free: self.options[1 - chosen].clone(),
            side: self.side,
            t,
            moving,
            accent: palette.accent,
            ink: on_accent(palette.accent),
            text: palette.text,
            attention: palette.attention,
            raised: palette.raised,
        };

        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let ringed = focus() == Focus::Keyboard;
        let mut down = use_state(|| None::<(f64, f64)>);
        let free_id = self.options[1 - chosen].id.clone();
        let side = self.side;
        let select = {
            let on_select = self.on_select.clone();
            move || {
                // While the slime moves a second change would snap it back to its start: it waits for it to land.
                if !moving {
                    on_select.call(free_id.clone());
                }
            }
        };
        let (tap, swipe, key) = (select.clone(), select.clone(), select);
        let mut width = use_state(|| 0.0_f32);

        rect()
            .width(Size::fill())
            .height(Size::px(HEIGHT))
            .corner_radius(22.)
            .border(
                Border::new()
                    .fill(if ringed { palette.text } else { palette.border })
                    .width(if ringed { 2. } else { 1. })
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_id(a11y_id)
            .a11y_role(AccessibilityRole::Switch)
            .a11y_alt(format!(
                "Showing {}. Press to show {}.",
                self.options[chosen].words,
                self.options[1 - chosen].words
            ))
            .a11y_focusable(true)
            .on_sized(move |e: Event<SizedEventData>| width.set_if_modified(e.area.width()))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                // The page under the switch must not turn when the finger swipes the switch.
                e.stop_propagation();
                let (at, on) = (e.global_location(), e.element_location());
                down.set(Some((at.x, on.x)));
            })
            .on_global_pointer_up(move |e: Event<PointerEventData>| {
                let Some((x, local)) = *down.peek() else {
                    return;
                };
                down.set(None);
                let dx = e.global_location().x - x;
                if dx * f64::from(side.inward()) > SWIPE {
                    swipe();
                    return;
                }
                if dx.abs() < SWIPE {
                    // A tap on the free half; the slime's own half is what is shown already.
                    let half = f64::from(width.peek().max(1.)) / 2.;
                    let on_free = match side {
                        Side::Right => local < half,
                        Side::Left => local >= half,
                    };
                    if on_free {
                        a11y_id.request_focus();
                        tap();
                    }
                }
            })
            .on_key_down(move |e: Event<KeyboardEventData>| {
                // The arrows, Enter and Space all choose the free word: there are only two.
                let chooses = match &e.key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::Enter) => {
                        true
                    }
                    Key::Character(c) => c == " ",
                    _ => false,
                };
                if chooses {
                    key();
                }
            })
            .background(RenderCallback::new(move |context| {
                let size = (context.size.width, context.size.height);
                let RenderTarget::Background {
                    canvas,
                    font_collection,
                } = &mut context.target
                else {
                    return;
                };
                if face.borrow().is_none() {
                    let found = font_collection
                        .find_typefaces(&["sans-serif", "Roboto"], FontStyle::bold())
                        .into_iter()
                        .next()
                        .or_else(|| font_collection.default_fallback());
                    *face.borrow_mut() = found;
                }
                let Some(typeface) = face.borrow().clone() else {
                    return;
                };
                let fonts = Fonts {
                    word: Font::from_typeface(typeface.clone(), WORD_SIZE),
                    count: Font::from_typeface(typeface, COUNT_SIZE),
                };
                draw(canvas, &fonts, &scene, size);
            }))
    }
}

/// What one frame of the switch shows.
struct Scene {
    /// The word in the slime: the chosen list.
    inside: SwitchOption,
    /// The word on the free side: the other list.
    free: SwitchOption,
    side: Side,
    t: f32,
    moving: bool,
    accent: Rgb,
    ink: Rgb,
    text: Rgb,
    attention: Rgb,
    raised: Rgb,
}

struct Fonts {
    word: Font,
    count: Font,
}

fn sk((r, g, b): Rgb) -> SkColor {
    SkColor::from_rgb(r, g, b)
}

fn sk_alpha(rgb: Rgb, alpha: f32) -> SkColor {
    sk(rgb).with_a((alpha.clamp(0., 1.) * 255.).round() as u8)
}

fn clamp01(x: f32) -> f32 {
    x.clamp(0., 1.)
}

/// Where `t` is between `a` and `b`, from 0 before `a` to 1 after `b`.
fn seg(t: f32, a: f32, b: f32) -> f32 {
    clamp01((t - a) / (b - a))
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

/// The same pseudo-random number for the same `i` and `k` at every frame, so that what drifts drifts smoothly.
fn rnd(i: usize, k: u32) -> f32 {
    let x = ((i as f64) * 12.9898 + f64::from(k) * 78.233).sin() * 43_758.545_3;
    (x - x.floor()) as f32
}

/// How long and how high the body is when `given` of its `rest` volume has gone out into the tendril: all of it is taken
/// from the far end, a full part then a tongue narrowing to the returned far height, `length × mean height` kept at
/// `rest - given`. Returns (length, far height).
fn body_shape(rest_length: f32, height: f32, given: f32) -> (f32, f32) {
    let rest = rest_length * height;
    let left = (rest - given) / rest;
    let far = height * (1. - 0.9 * (1. - left));
    (
        rest_length * left * height / (0.6 * height + 0.2 * (height + far)),
        far,
    )
}

/// A word laid out letter by letter, so that the slime can take it apart.
struct Laid {
    letters: Vec<(String, f32, f32)>,
    /// The count after the word, and where its middle stands.
    count: (String, f32),
    /// The asking badge, when some ask: its centre and number.
    badge: Option<(f32, f32, String)>,
    /// The middle of the line it stands on.
    cy: f32,
}

fn lay(fonts: &Fonts, option: &SwitchOption, x: f32, cy: f32) -> Laid {
    let (width, _) = fonts.word.measure_str(&option.words, None);
    let left = x - width / 2. - 8.;
    let mut letters = Vec::new();
    for (at, letter) in option.words.char_indices() {
        let before = fonts.word.measure_str(&option.words[..at], None).0;
        let own = fonts
            .word
            .measure_str(letter.encode_utf8(&mut [0; 4]), None)
            .0;
        letters.push((letter.to_string(), left + before + own / 2., own));
    }
    let badge =
        (option.asking > 0).then(|| (left + width + 28., cy - 12., option.asking.to_string()));
    Laid {
        letters,
        count: (option.count.to_string(), left + width + 12.),
        badge,
        cy,
    }
}

/// The baseline of text of `font` whose middle is at `y`.
fn baseline(font: &Font, y: f32) -> f32 {
    let (_, metrics) = font.metrics();
    y - (metrics.ascent + metrics.descent) / 2.
}

/// One letter centred on (`x`, `y`), turned by `turn` degrees, scaled, blurred by `blur` and seen at `alpha`.
#[allow(clippy::too_many_arguments)]
fn letter(
    canvas: &Canvas,
    font: &Font,
    (text, _, width): &(String, f32, f32),
    (x, y): (f32, f32),
    turn: f32,
    scale: f32,
    blur: f32,
    color: SkColor,
) {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    if blur > 0.05 {
        paint.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, blur, false));
    }
    canvas.save();
    canvas.translate((x, y));
    if turn.abs() > 0.01 {
        canvas.rotate(turn, None);
    }
    if (scale - 1.).abs() > 0.001 {
        canvas.scale((scale, scale));
    }
    canvas.draw_str(text, (-width / 2., baseline(font, 0.)), font, &paint);
    canvas.restore();
}

/// The count and the badge after a word, seen at `alpha` and moved by (`dx`, `dy`).
fn extras(
    canvas: &Canvas,
    fonts: &Fonts,
    laid: &Laid,
    scene: &Scene,
    ink: Rgb,
    alpha: f32,
    (dx, dy): (f32, f32),
) {
    if alpha <= 0.01 {
        return;
    }
    let cy = laid.cy;
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(sk_alpha(ink, alpha * 0.8));
    let (count, x) = &laid.count;
    let width = fonts.count.measure_str(count, None).0;
    canvas.draw_str(
        count,
        (x + dx - width / 2., baseline(&fonts.count, cy + dy)),
        &fonts.count,
        &paint,
    );
    if let Some((bx, by, number)) = &laid.badge {
        paint.set_color(sk_alpha(scene.attention, alpha));
        canvas.draw_circle((bx + dx, by + dy), 8., &paint);
        paint.set_color(sk_alpha(on_accent(scene.attention), alpha));
        let width = fonts.count.measure_str(number, None).0;
        canvas.draw_str(
            number,
            (bx + dx - width / 2., baseline(&fonts.count, by + dy)),
            &fonts.count,
            &paint,
        );
    }
}

/// Everything drawn into the goo: shapes near each other melt into one and pull threads as they part.
fn goo(
    canvas: &Canvas,
    accent: SkColor,
    shapes: impl FnOnce(&dyn Fn(f32, f32, f32), &dyn Fn(f32, f32, f32, f32)),
) {
    let threshold = color_filters::matrix_row_major(
        &[
            1., 0., 0., 0., 0., //
            0., 1., 0., 0., 0., //
            0., 0., 1., 0., 0., //
            0., 0., 0., 22., -9.,
        ],
        None,
    );
    let filter = image_filters::color_filter(
        threshold,
        image_filters::blur((5., 5.), None, None, None),
        None,
    );
    let glow = filter.and_then(|goo| {
        image_filters::drop_shadow(
            (0., 0.),
            (4., 4.),
            accent.with_a(115),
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
    let blob = |x: f32, y: f32, r: f32| {
        if r > 0.3 {
            canvas.draw_circle((x, y), r, &ink);
        }
    };
    // A rounded bar from `a` to `b` around `cy`, `high` tall, with ends no rounder than `round`.
    let bar = |a: f32, b: f32, cy: f32, high: f32| {
        let (left, right) = (a.min(b), a.max(b));
        let width = right - left;
        if width > 0.5 && high > 0.5 {
            let radius = (high / 2.).min(width / 2.).min(18.);
            canvas.draw_rrect(
                RRect::new_rect_xy(
                    SkRect::from_xywh(left, cy - high / 2., width, high),
                    radius,
                    radius,
                ),
                &ink,
            );
        }
    };
    shapes(&blob, &bar);
    canvas.restore();
}

/// One of the slime's twelve drops, two rows of six riding in the body, each late by its own share.
struct Drop {
    index: usize,
    across: f32,
    down: f32,
    /// One of the far half, which leaves for the tendril; the near half stays in the body.
    out: bool,
    /// How far it has gone to the tip, and how far it has come back home.
    go: f32,
    back: f32,
}

fn drops(side: Side, t: f32) -> Vec<Drop> {
    (0..12)
        .map(|index| {
            let column = index % 6;
            let late = ((index * 37) % 11) as f32 / 11.;
            // 0 is the farthest from the free side.
            let order = match side {
                Side::Right => 5 - column,
                Side::Left => column,
            } as f32;
            let out = order <= 2.;
            // The ones nearest the body leave first; the farthest are left behind where the body was.
            let leave = 0.05 + (2. - order) * 0.05 + late * 0.05;
            Drop {
                index,
                across: (column as f32 + 0.5) / 6.,
                down: if index < 6 { 0.3 } else { 0.7 },
                out,
                go: if out {
                    in_out(seg(t, leave, leave + 0.24))
                } else {
                    0.
                },
                back: if out {
                    elastic(seg(t, 0.56 + (1. - order / 2.) * 0.06 + late * 0.05, 1.))
                } else {
                    0.
                },
            }
        })
        .collect()
}

fn draw(canvas: &Canvas, fonts: &Fonts, scene: &Scene, (width, height): (f32, f32)) {
    canvas.draw_color(sk(scene.raised), None);
    let side = scene.side;
    let (slime, free) = match side {
        Side::Right => ((width / 2., width - PAD), (PAD, width / 2.)),
        Side::Left => ((PAD, width / 2.), (width / 2., width - PAD)),
    };
    let centre = |(a, b): (f32, f32)| (a + b) / 2.;
    let cy = height / 2.;
    let h = height - 2. * PAD;
    let inward = side.inward();
    let accent = sk(scene.accent);
    let ink = scene.ink;
    let rest_seat = |across: f32, down: f32| {
        (
            lerp(slime.0 + 10., slime.1 - 10., across),
            cy + (down - 0.5) * h * 0.5,
        )
    };

    if !scene.moving {
        goo(canvas, accent, |blob, bar| {
            bar(slime.0 + 2., slime.1 - 2., cy, h);
            for drop in drops(side, 1.) {
                let (x, y) = rest_seat(drop.across, drop.down);
                blob(x, y, h * 0.3);
            }
        });
        let inside = lay(fonts, &scene.inside, centre(slime), cy);
        for glyph in &inside.letters {
            letter(
                canvas,
                &fonts.word,
                glyph,
                (glyph.1, cy),
                0.,
                1.,
                0.,
                sk(ink),
            );
        }
        extras(canvas, fonts, &inside, scene, ink, 1., (0., 0.));
        let outside = lay(fonts, &scene.free, centre(free), cy);
        for glyph in &outside.letters {
            letter(
                canvas,
                &fonts.word,
                glyph,
                (glyph.1, cy),
                0.,
                1.,
                0.,
                sk(scene.text),
            );
        }
        extras(canvas, fonts, &outside, scene, scene.text, 1., (0., 0.));
        return;
    }

    let t = scene.t;
    // Where the slime's body meets the free side, and where the word goes from and to.
    let edge = match side {
        Side::Right => slime.0 + 2.,
        Side::Left => slime.1 - 2.,
    };
    let (home, start) = (centre(slime), centre(free));

    // The pull: the word first gives a little against it, as if heavy, then comes faster and faster.
    let pull = seg(t, 0.18, 0.62);
    let dragged = if pull < 0.2 {
        -0.07 * (PI * pull / 0.2).sin()
    } else {
        in_out((pull - 0.2) / 0.8)
    };
    let word_x = lerp(start, home, dragged.clamp(-0.2, 1.));
    let stretch = 1. + 0.22 * (PI * pull).sin();

    // The tendril, out to the word and then shortening with it; its tip swells around the word, then is the body.
    let shoot = ease_out(seg(t, 0., 0.2));
    let tip_x = if pull > 0. {
        word_x
    } else {
        lerp(edge, start, shoot)
    };
    let grip = (PI * seg(t, 0.1, 0.66)).sin();
    let recoil = elastic(seg(t, 0.58, 1.));

    // The volume: what is out of the body is taken from it.
    let rest_length = slime.1 - slime.0 - 4.;
    let rest = rest_length * h;
    let thick = lerp(6., 16., grip) * if t < 0.62 { 1. } else { 0. };
    let tip_r = lerp(4., 22., grip) * if t < 0.7 { 1. } else { 0. };
    let outside = (inward * (edge - tip_x)).max(0.);
    let tip_out = if tip_r > 0. {
        PI * tip_r * tip_r * clamp01((outside + tip_r) / (2. * tip_r))
    } else {
        0.
    };
    let drops = drops(side, t);
    let drops_out: f32 = drops
        .iter()
        .filter(|drop| drop.out)
        .map(|drop| {
            let r = lerp(h * 0.3, 7., drop.go);
            PI * r * r * clamp01((drop.go - 0.15) / 0.25) * (1. - clamp01(drop.back))
        })
        .sum();
    let given = (rest * 0.6).min(outside * thick + tip_out + drops_out);
    let drain = given / rest;
    let (mut body_length, far_h) = body_shape(rest_length, h, given);
    let mut body_h = h;
    // As it swallows it wobbles, taller and shorter, then lower and longer, the same volume.
    let settle_t = seg(t, 0.58, 1.);
    let wobble = 0.16 * (PI * 3. * settle_t).sin() * (1. - settle_t).powi(2);
    body_h *= 1. + wobble;
    body_length /= 1. + wobble;
    // Drawn back from the far end; centred again once it has swallowed.
    let near = edge + inward * (rest_length - body_length) / 2. * seg(t, 0.62, 0.7);
    let far = near + inward * body_length;
    let neck = near + inward * body_length * 0.6;
    // Inside, everything is carried with the body as it draws back.
    let in_body = |x: f32, y: f32| {
        (
            near + (x - edge) * (body_length / rest_length),
            cy + (y - cy) * (body_h / h),
        )
    };
    let thin = (body_h / h).min(1.);
    let alive = (PI * clamp01(t)).sin();

    goo(canvas, accent, |blob, bar| {
        bar(near, neck + inward * body_h / 2., cy, body_h);
        // The tongue is not a clean shape: each lump swells and sags on its own, the more the more it drains.
        let tongue_h = far_h * (1. + wobble) * (body_h / h);
        for k in 0..=6 {
            let share = k as f32 / 6.;
            let r = lerp(body_h / 2., tongue_h / 2., share)
                * (1. + 0.14 * drain * (t * 23. + k as f32 * 2.7).sin() * share);
            let lag = inward * 6. * drain * (t * 9. + k as f32 * 1.3).sin() * share;
            blob(
                lerp(neck, far - inward * r, share) + lag,
                cy + (t * 15. + k as f32 * 1.9).sin() * 3.5 * drain * share,
                r,
            );
        }
        bar(edge, tip_x, cy, thick);
        // What flows in the tendril: lumps running out while it reaches, and back into the body while it pulls.
        let flow = if pull > 0. { -1. } else { 1. };
        for k in 0..4 {
            let f = ((k as f32 / 4. + flow * t * 3.2) % 1. + 1.) % 1.;
            blob(
                lerp(edge, tip_x, f),
                cy + (t * 19. + k as f32 * 2.1).sin() * 2.,
                thick * (0.62 + 0.22 * (t * 13. + k as f32 * 1.7).sin()) * (PI * f).sin(),
            );
        }
        blob(tip_x, cy, tip_r);
        for drop in &drops {
            let i = drop.index as f32;
            let (rest_x, rest_y) = rest_seat(drop.across, drop.down);
            let (hx, hy) = in_body(rest_x, rest_y);
            // Each drop stirs on its own: a slow sway, different for every drop.
            let (sx, sy) = (
                (t * 17. + i * 1.7).sin() * 2.2 * alive,
                (t * 13. + i * 2.3).cos() * 2. * alive,
            );
            let r_rest = h * 0.3;
            if !drop.out {
                blob(hx + sx, hy + sy, r_rest * thin);
                continue;
            }
            // An outgoing drop is not carried back with the body: it waits where it rested.
            if drop.go <= 0. {
                blob(
                    rest_x + sx * 0.5,
                    rest_y + sy * 0.5,
                    r_rest * 0.8 + 1.5 * (t * 21. + i).sin(),
                );
                continue;
            }
            // Its seat in the tip, around the word, turning slowly while the tip holds it.
            let angle = i * 2.1 + t * 5.;
            let (tx, ty) = (
                tip_x + angle.cos() * tip_r * 0.55,
                cy + angle.sin() * tip_r * 0.4,
            );
            let sway = (PI * drop.go).sin() * (drop.down - 0.5) * h * 0.6;
            let mut x = lerp(rest_x, tx, drop.go);
            let mut y = lerp(rest_y, ty, drop.go) + sway;
            let mut r = lerp(r_rest * 0.8, 7., (PI * drop.go).sin() * 0.7 + drop.go * 0.3);
            if drop.back > 0. {
                // Thrown home from where the tip let it go, in an arc, landing soft.
                let settled = clamp01(drop.back);
                x = lerp(tx, hx, drop.back);
                y = lerp(ty, hy, settled) + (PI * settled).sin() * (drop.down - 0.5) * h * 0.8;
                r = lerp(r, r_rest * thin, settled);
            }
            blob(x + sx, y + sy, r);
        }
    });

    // The old word, digested: letters loosen and tremble, are pushed away from the word coming in, tumble, shrink and blur;
    // each becomes a dark bubble that rises and bursts.
    let digest = seg(t, 0.16, 0.78);
    let darker = {
        let (r, g, b) = scene.accent;
        let dim = |c: u8| (f32::from(c) * 0.72) as u8;
        (dim(r), dim(g), dim(b))
    };
    let old = lay(fonts, &scene.free, home, cy);
    let (count_x, count_y) = in_body(old.count.1, cy);
    extras(
        canvas,
        fonts,
        &old,
        scene,
        ink,
        1. - seg(digest, 0., 0.3),
        (count_x - old.count.1, count_y - cy),
    );
    let mut bubble = Paint::default();
    bubble.set_anti_alias(true);
    for (i, glyph) in old.letters.iter().enumerate() {
        let n = i as f32;
        let loose = seg(digest, n * 0.025, 0.42 + n * 0.025);
        let tremble = (t * 90. + n * 2.).sin() * 1.4 * seg(t, 0.18, 0.3) * (1. - loose);
        // Pushed away from the word coming in, toward the far end of the body, and down into it.
        let dx = inward * (14. + rnd(i, 1) * 46.) * loose;
        let dy = (rnd(i, 2) - 0.5) * 18. * loose + 10. * loose * loose;
        let turn = (rnd(i, 3) - 0.5) * 220. * loose;
        let (x, y) = in_body(glyph.1 + dx + tremble, cy + dy);
        letter(
            canvas,
            &fonts.word,
            glyph,
            (x, y),
            turn,
            1. - 0.85 * loose,
            loose * 2.2,
            sk_alpha(ink, 1. - seg(loose, 0.6, 1.)),
        );
        // The bubble it turns into, rising and bursting.
        let rise = seg(digest, 0.45 + n * 0.025, 0.95 + n * 0.005);
        if rise > 0. && rise < 1. {
            let by = y - 22. * rise;
            let r = 3.5 * (PI * (rise * 1.3).min(1.)).sin();
            bubble.set_style(PaintStyle::Fill);
            bubble.set_color(sk_alpha(darker, 1. - seg(rise, 0.8, 1.)));
            canvas.draw_circle((x, by), r.max(0.), &bubble);
            if rise > 0.82 {
                bubble.set_style(PaintStyle::Stroke);
                bubble.set_stroke_width(0.8);
                bubble.set_color(sk_alpha(darker, 1. - seg(rise, 0.82, 1.)));
                canvas.draw_circle((x, by), r.max(0.) * 1.8 * seg(rise, 0.82, 1.), &bubble);
            }
        }
    }

    // The new word, gripped and dragged: stretched while it is pulled hardest, its far letters trailing; it takes the slime's
    // ink as the slime covers it, and settles with the body.
    let covered = seg(t, 0.4, 0.6) > 0.5;
    let color = if covered { ink } else { scene.text };
    let new = lay(fonts, &scene.inside, word_x, cy);
    let (sx, sy) = if t > 0.6 {
        let settle = 1. + 0.07 * (PI * seg(t, 0.58, 0.85)).sin() * (1. - recoil * 0.4);
        (settle, settle)
    } else {
        (stretch, 1. / stretch.sqrt())
    };
    canvas.save();
    canvas.translate((word_x, cy));
    canvas.scale((sx, sy));
    canvas.translate((-word_x, -cy));
    for glyph in &new.letters {
        let lag = (glyph.1 - word_x) * inward * -0.25 * (PI * pull).sin();
        letter(
            canvas,
            &fonts.word,
            glyph,
            (glyph.1 + lag, cy),
            0.,
            1.,
            0.,
            sk(color),
        );
    }
    extras(canvas, fonts, &new, scene, color, 1., (0., 0.));
    canvas.restore();

    // The old word, written back by hand where the new one stood: a stroke drawn along each letter, then filled.
    let write = seg(t, 0.66, 1.);
    if write > 0. {
        let hand = lay(fonts, &scene.free, start, cy);
        for (i, glyph) in hand.letters.iter().enumerate() {
            let own = seg(write, i as f32 * 0.05, 0.55 + i as f32 * 0.05);
            handwrite(canvas, &fonts.word, glyph, cy, ease_out(own), scene.text);
            letter(
                canvas,
                &fonts.word,
                glyph,
                (glyph.1, cy),
                0.,
                1.,
                0.,
                sk_alpha(scene.text, seg(own, 0.55, 1.)),
            );
        }
        extras(
            canvas,
            fonts,
            &hand,
            scene,
            scene.text,
            seg(write, 0.75, 1.),
            (0., 0.),
        );
    }
}

/// A letter's outline drawn as by a pen, `drawn` of each of its strokes so far.
fn handwrite(
    canvas: &Canvas,
    font: &Font,
    (text, x, width): &(String, f32, f32),
    cy: f32,
    drawn: f32,
    color: Rgb,
) {
    if drawn <= 0. {
        return;
    }
    let Some(glyph) = font.str_to_glyphs_vec(text).first().copied() else {
        return;
    };
    let Some(path) = font.get_path(glyph) else {
        return;
    };
    let bounds = path.bounds();
    // A stroke of a letter is never longer than this, so a dash this long draws each stroke from its start.
    let length = 2.6 * (bounds.width() + bounds.height());
    let mut pen = Paint::default();
    pen.set_anti_alias(true);
    pen.set_style(PaintStyle::Stroke);
    pen.set_stroke_width(0.9);
    pen.set_color(sk(color));
    pen.set_path_effect(PathEffect::dash(&[length * drawn + 0.01, length * 2.], 0.));
    canvas.save();
    canvas.translate((x - width / 2., baseline(font, cy)));
    canvas.draw_path(&path, &pen);
    canvas.restore();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The slime keeps its volume: what goes out into the tendril is what the body loses, all of it from the far end, which
    /// narrows as it drains.
    #[test]
    fn the_body_loses_what_the_tendril_takes() {
        let (length, height) = (170., 48.);
        let (same, far) = body_shape(length, height, 0.);
        assert!((same - length).abs() < 0.01 && (far - height).abs() < 0.01);
        for given in [500., 1500., 3000.] {
            let (shorter, narrower) = body_shape(length, height, given);
            let kept = shorter * (0.6 * height + 0.2 * (height + narrower));
            assert!(
                (kept - (length * height - given)).abs() < 0.5,
                "{given}: {kept}"
            );
            assert!(shorter < length && narrower < height);
        }
    }

    #[test]
    fn a_side_is_found_again_by_the_name_it_is_kept_under() {
        for side in Side::ALL {
            assert_eq!(Side::from_id(side.id()), Some(side));
        }
        assert_eq!(Side::from_id("up"), None);
        assert_eq!(Side::default(), Side::Right);
    }

    /// The far half of the drops leaves for the tendril, the farthest last; all of them are home when the move ends.
    #[test]
    fn the_far_drops_leave_and_come_home() {
        for side in Side::ALL {
            let early = drops(side, 0.12);
            assert_eq!(early.iter().filter(|drop| drop.out).count(), 6);
            let (far_column, near_column) = match side {
                Side::Right => (5, 3),
                Side::Left => (0, 2),
            };
            let gone = |column: usize| {
                early
                    .iter()
                    .filter(move |drop| drop.index % 6 == column)
                    .map(|drop| drop.go)
            };
            let far_most = gone(far_column).fold(0., f32::max);
            let near_least = gone(near_column).fold(1., f32::min);
            assert!(far_most < near_least, "{side:?}: {far_most} {near_least}");
            assert!(
                drops(side, 1.)
                    .iter()
                    .all(|drop| !drop.out || drop.back >= 1.)
            );
        }
    }
}
