//! The About page's voluntary support block, as Peersus has it: a few words, a button that opens the creator's Ko-fi page in
//! the browser, and what a tip is and is not. Opening About is inert; only a press opens the page.
//!
//! The button is a cup of coffee made of the same goo as Athena's slime: a drop gathers under the rim, hangs, lets go and falls
//! into the coffee, which takes it in with a splash and a ripple while steam rises from the surface. With reduced motion, and
//! whenever the button is off screen, the cup is still and nothing is drawn again.
use std::f32::consts::{PI, TAU};

use freya::{
    animation::*,
    engine::prelude::{
        Canvas, Color as SkColor, Paint, PaintStyle, PathBuilder, SaveLayerRec, color_filters,
        image_filters,
    },
    prelude::*,
};

use crate::{Link, about::support, theme::Palette};

#[derive(PartialEq)]
pub struct Support {
    pub palette: Palette,
    pub link: Link,
    /// The person's motion choice: the cup keeps its look but stops moving.
    pub reduced: bool,
}

/// One drop, from gathering under the rim to the coffee settling after it, in milliseconds; the next starts after a rest.
const DRIP_MS: u64 = 3_200;
const REST_MS: u64 = 1_400;
/// The share of a drip when the drop lets go of the rim, and when it reaches the coffee.
const LET_GO: f32 = 0.42;
const IMPACT: f32 = 0.6;
const HEIGHT: f32 = 60.;

const ESPRESSO: (u8, u8, u8) = (40, 24, 15);
const COFFEE: (u8, u8, u8) = (122, 74, 38);
const CREMA: (u8, u8, u8) = (214, 160, 98);

impl Component for Support {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let mut unavailable = use_state(|| false);
        let mut visible = use_state(|| false);
        let drip = use_animation(|_| {
            AnimNum::new(0., 1.)
                .time(DRIP_MS)
                .function(Function::Linear)
        });
        let reduced = self.reduced;
        // One loop at most: the one started for the last change is ended before another starts, and none runs off screen or
        // with reduced motion.
        let mut looping: State<Option<TaskHandle>> = use_state(|| None);
        use_side_effect_with_deps(&(reduced, visible()), move |&(reduced, shown)| {
            let running = looping.write().take();
            if let Some(task) = running {
                task.cancel();
            }
            if reduced || !shown {
                return;
            }
            let mut drip = drip;
            looping.set(Some(spawn(async move {
                loop {
                    drip.reset();
                    drip.start();
                    timer(std::time::Duration::from_millis(DRIP_MS + REST_MS)).await;
                }
            })));
        });
        use_drop(move || {
            let running = looping.write().take();
            if let Some(task) = running {
                task.cancel();
            }
        });
        let t = if reduced { 0. } else { drip.get().value() };
        let still = reduced;

        let link = self.link.clone();
        let button = rect()
            .width(Size::fill())
            .height(Size::px(HEIGHT))
            .corner_radius(16.)
            .main_align(Alignment::center())
            .cross_align(Alignment::center())
            .padding((0., 18.))
            .background(RenderCallback::new(move |context| {
                let size = (context.size.width, context.size.height);
                let RenderTarget::Background { canvas, .. } = &context.target else {
                    return;
                };
                paint_cup(canvas, size, t, still);
            }))
            .on_visible(move |_| visible.set(true))
            .on_hidden(move |_| visible.set(false))
            .shadow(
                Shadow::new()
                    .blur(12.)
                    .spread(1.)
                    .color(Color::from_argb(90, 122, 74, 38)),
            )
            .a11y_role(AccessibilityRole::Link)
            .a11y_alt("Support on Ko-fi, opens the browser")
            .on_press(move |_| unavailable.set(link.0.open_url(support::KO_FI_URL).is_err()))
            .child(
                label()
                    .text("☕  Support on Ko-fi")
                    .color(Color::WHITE)
                    .font_size(16.)
                    .font_weight(FontWeight::BOLD)
                    // The label spans the button, so centred text is centred in the button, on one line or two.
                    .width(Size::fill())
                    .text_align(TextAlign::Center),
            );
        let note = |words: &str, ink| label().text(words.to_owned()).color(ink).font_size(13.);
        rect()
            .width(Size::fill())
            .spacing(12.)
            .child(
                label()
                    .text(support::TITLE)
                    .color(palette.text)
                    .font_size(16.)
                    .font_weight(FontWeight::BOLD),
            )
            .child(label().text(support::DESCRIPTION).color(palette.text).font_size(14.))
            .child(button)
            .child(note("Opens ko-fi.com in your browser.", palette.muted))
            .maybe_child(unavailable().then(|| {
                note(
                    "Could not open a browser. You can open https://ko-fi.com/DarkPhilosophy yourself.",
                    palette.danger,
                )
            }))
            .child(note(support::PAYMENT_NOTE, palette.muted))
            .child(note(support::TERMS, palette.muted))
    }
}

fn rgb((r, g, b): (u8, u8, u8), alpha: f32) -> SkColor {
    SkColor::from_argb((alpha.clamp(0., 1.) * 255.).round() as u8, r, g, b)
}

fn seg(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0., 1.)
}

/// Where the drop is `t` into a drip under a rim at `spout`: its centre and radius, and how long the neck that still holds it
/// to the rim is (0 once it has let go); `None` once it is in the coffee.
fn drop_at(t: f32, spout: f32, surface: f32) -> Option<((f32, f32), f32, f32)> {
    if t < LET_GO {
        // It gathers, swelling and sagging under the rim; the neck stretches as it grows heavy.
        let grow = seg(t, 0., LET_GO);
        let radius = 1.5 + 4.5 * grow.sqrt();
        let hang = radius + 6. * grow * grow;
        Some(((spout, hang), radius, hang - radius))
    } else if t < IMPACT {
        // It falls faster and faster, a little long while it falls.
        let fall = seg(t, LET_GO, IMPACT);
        let start = 6. + 6.;
        let y = start + (surface - start) * fall * fall;
        Some(((spout, y), 6., 0.))
    } else {
        None
    }
}

/// The cup: espresso above, coffee below with its crema, the drop and its splash in goo, steam rising, `t` into a drip.
fn paint_cup(canvas: &Canvas, (width, height): (f32, f32), t: f32, still: bool) {
    canvas.draw_color(rgb(ESPRESSO, 1.), None);
    let level = height * 0.72;
    let spout = width * 0.82;
    let since = (t - IMPACT).max(0.) / (1. - IMPACT);
    let splash = if still || t < IMPACT {
        0.
    } else {
        5. * (1. - since).powi(2)
    };
    let surface = |x: f32| -> f32 {
        if still {
            return level + 1.2 * (x * 0.05).sin();
        }
        // The calm sway of the coffee, whole waves in a drip so that the next drip goes on from where this one ends, and the
        // ring the drop makes, travelling out from where it fell.
        let calm = 1.8 * (x * 0.045 + TAU * t * 2.).sin() + 0.9 * (x * 0.11 - TAU * t * 3.).sin();
        let away = (x - spout).abs();
        let ring = splash * (-away / 50.).exp() * (away * 0.2 - since * 26.).cos();
        level + calm + ring
    };

    // The coffee, the drop and the splash melt into each other in the goo, as the slime does.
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
        image_filters::blur((3.5, 3.5), None, None, None),
        None,
    );
    let mut layer = Paint::default();
    layer.set_image_filter(goo);
    canvas.save_layer(&SaveLayerRec::default().paint(&layer));
    let mut ink = Paint::default();
    ink.set_anti_alias(true);
    ink.set_style(PaintStyle::Fill);
    ink.set_color(rgb(COFFEE, 1.));
    let mut coffee = PathBuilder::new();
    coffee.move_to((-8., height + 8.));
    let mut x = -8.;
    while x <= width + 8. {
        coffee.line_to((x, surface(x)));
        x += 4.;
    }
    coffee.line_to((width + 8., height + 8.)).close();
    canvas.draw_path(&coffee.detach(), &ink);
    // The rim it drips from: a lip along the top edge, thicker where the drop gathers.
    canvas.draw_circle((spout, -2.), 5., &ink);
    if !still {
        if let Some(((x, y), radius, neck)) = drop_at(t, spout, level) {
            canvas.draw_circle((x, y), radius, &ink);
            // The neck: a thread of small drops the goo draws into one, thinning as it stretches.
            let beads = 4;
            for bead in 1..=beads {
                let along = bead as f32 / (beads + 1) as f32;
                canvas.draw_circle(
                    (x, y - radius - neck * along),
                    (2.2 - along * 1.4) * (1. - seg(t, 0.36, LET_GO)),
                    &ink,
                );
            }
        }
        // The splash: three drops thrown up from where it fell, falling back in.
        if t >= IMPACT && since < 0.55 {
            let flight = since / 0.55;
            for (spread, rise) in [(-9., 15.), (2., 20.), (11., 13.)] {
                let up = rise * 4. * flight * (1. - flight);
                canvas.draw_circle(
                    (spout + spread * flight, level - up),
                    2.6 * (1. - flight * 0.5),
                    &ink,
                );
            }
        }
    }
    canvas.restore();

    // The crema along the surface, a lighter line that rides the waves.
    let mut crema = Paint::default();
    crema.set_anti_alias(true);
    crema.set_style(PaintStyle::Stroke);
    crema.set_stroke_width(2.5);
    crema.set_color(rgb(CREMA, 0.8));
    let mut line = PathBuilder::new();
    line.move_to((0., surface(0.) + 1.5));
    let mut x = 4.;
    while x <= width {
        line.line_to((x, surface(x) + 1.5));
        x += 4.;
    }
    canvas.draw_path(&line.detach(), &crema);

    // Steam: two wisps rising from the coffee and fading, each its own curl.
    if !still {
        let mut steam = Paint::default();
        steam.set_anti_alias(true);
        steam.set_style(PaintStyle::Stroke);
        steam.set_stroke_width(2.);
        steam.set_stroke_cap(freya::engine::prelude::PaintCap::Round);
        for (at, phase) in [(0.08_f32, 0.), (0.16, 0.45)] {
            let rise = (t + phase) % 1.;
            let x0 = width * at;
            let mut wisp = PathBuilder::new();
            // A soft S that drifts up and sways: many short steps, so that it is a curl and never a zigzag.
            let top = level - 10. - rise * 22.;
            let length = 18.;
            wisp.move_to((x0 + 2.2 * (rise * TAU).sin(), top + length));
            for step in 1..=24 {
                let k = step as f32 / 24.;
                let y = top + length - k * length;
                let sway = (k * PI * 1.2 + rise * TAU).sin() * (1.2 + 1.6 * k);
                wisp.line_to((x0 + sway, y));
            }
            steam.set_color(SkColor::from_argb(
                (120. * (PI * rise).sin()).round() as u8,
                255,
                240,
                225,
            ));
            canvas.draw_path(&wisp.detach(), &steam);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drop gathers under the rim, lets go, falls to the coffee faster and faster, and is gone once in it.
    #[test]
    fn the_drop_hangs_falls_and_is_taken_in() {
        let (spout, surface) = (300., 36.);
        let hanging = drop_at(0.2, spout, surface).unwrap();
        assert!(hanging.2 > 0., "a hanging drop has a neck");
        let early = drop_at(LET_GO + 0.02, spout, surface).unwrap();
        let late = drop_at(IMPACT - 0.02, spout, surface).unwrap();
        assert_eq!(early.2, 0.);
        assert!(late.0.1 > early.0.1 && late.0.1 <= surface);
        assert!(drop_at(IMPACT + 0.01, spout, surface).is_none());
    }
}
