use super::*;
use crate::about::support;
use std::f32::consts::PI;
const FLIGHT_MS: u64 = 3200;
const CYCLE_MS: u64 = FLIGHT_MS + 1400;
const GOLD: u32 = 0xf3c77d;
const NIGHT: u32 = 0x0c0b10;

fn phase(elapsed: Duration, still: bool) -> (f32, Option<Duration>) {
    if still {
        return (0., None);
    }
    let ms = (elapsed.as_millis() % u128::from(CYCLE_MS)) as u64;
    if ms >= FLIGHT_MS {
        return (1., Some(Duration::from_millis(CYCLE_MS - ms)));
    }
    (
        ms as f32 / FLIGHT_MS as f32,
        Some(Duration::from_millis(33)),
    )
}
fn star(s: &mut Scene<u64>, x: f32, y: f32, r: f32, color: u32) {
    for i in 0..6 {
        let f = i as f32 / 6.;
        let reach = r * (1. - f).powi(2);
        let width = r * (0.05 + f * 0.32);
        s.quad(
            Rect::new(x - width, y - reach, width * 2., reach * 2.),
            width,
            color,
        );
        s.quad(
            Rect::new(x - reach * 0.78, y - width, reach * 1.56, width * 2.),
            width,
            color,
        );
    }
}

// Twin trails trace the wings of the mark, converging in a brief flare.
fn aurora(s: &mut Scene<u64>, r: Rect, t: f32) {
    let cx = r.x + r.w - 42.;
    let cy = r.y + r.h * 0.5;
    let span = (r.w - 48.).clamp(20., 355.);
    let progress = (t / 0.75).min(1.);
    let head = progress * progress * (3. - 2. * progress);
    let flare = ((t - 0.60) * PI / 0.40).clamp(0., PI).sin();
    for radius in [29., 23., 16.] {
        let radius = radius + flare * 3.;
        s.quad(
            Rect::new(cx - radius, cy - radius, radius * 2., radius * 2.),
            radius,
            0x443425,
        );
        let inner = radius - 1.;
        s.quad(
            Rect::new(cx - inner, cy - inner, inner * 2., inner * 2.),
            inner,
            NIGHT,
        );
    }
    let steps = (span / 3.).ceil() as usize;
    for sign in [-1., 1.] {
        for i in 0..=steps {
            let f = i as f32 / steps as f32;
            let x = cx - span * (1. - f);
            let y = cy + sign * (PI * f).sin() * (18. + 10. * f);
            let tail = (1. - (head - f).abs() * 6.).max(0.) * (PI * progress).sin().max(0.);
            let size = 1. + tail * 3.;
            let ink = if tail > 0.6 {
                0xffefbb
            } else if tail > 0.15 {
                GOLD
            } else {
                0x725335
            };
            s.quad(
                Rect::new(x - size * 0.5, y - size * 0.5, size, size),
                size * 0.5,
                ink,
            );
            if i % 15 == 7 {
                star(s, x, y, 3. + 4. * tail, GOLD);
            }
        }
    }
    star(s, cx, cy, 12. + flare * 8., GOLD);
    star(s, cx, cy, 5. + flare * 5., 0xfff4db);
}
impl Ui<'_> {
    pub fn support(&mut self) {
        let r = self.row(96.).inset(0., 5.);
        if self.s.visible(r).h > 0. {
            let id = self.ids.bind(Action::Url(support::KO_FI_URL.to_owned()));
            self.s.control(r, id);
            let hot = self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id);
            let still = self.app.reduced_motion();
            let elapsed = self.app.entered.map_or(Duration::ZERO, |start| {
                self.s.now().saturating_duration_since(start)
            });
            let (t, next) = phase(elapsed, still);
            if let Some(after) = next {
                self.s.request_frame_in(after);
            }
            self.s.quad(r, 14., if hot { GOLD } else { 0x634b2f });
            let stroke = if hot { 2. } else { 1. };
            self.s.quad(r.inset(stroke, stroke), 13., NIGHT);
            let mark = if r.w < 300. { 38. } else { 48. };
            let x = mark + 28.;
            self.app
                .assets
                .mark
                .paint(self.s, r.at(14., (r.h - mark) * 0.5, mark, mark));
            let width = (r.w - x - 88.).max(45.);
            let brand = "A T H E N A";
            let serif = &self.app.assets.serif;
            let size = (23. * self.s.text_scale)
                .min(26.)
                .min(width / serif.width(brand, 1.).max(1.));
            serif.paint(self.s, r.at(x, 42. - size, width, 31.), size, GOLD, brand);
            let open = self.say(t!("Open Ko-fi  ↗"));
            xen::Label::new(&open, 14., if hot { GOLD } else { 0xffefd7 })
                .shrink_to_fit(10.)
                .paint(self.s, r.at(x, 45., width, 26.));
            let left = x + serif.width(brand, size).max(86.) + 10.;
            let art = r.at(left, 0., r.w - left, r.h);
            if art.w > 64. {
                self.s.clip(art, |s| aurora(s, art, t));
            }
        }
        self.paragraph(Sentence::titled(support::DESCRIPTION), self.p.ink);
        self.text(Sentence::titled(support::PAYMENT_NOTE));
        self.text(Sentence::titled(support::TERMS));
    }
}
#[test]
fn motion_rests_and_stops_when_reduced() {
    assert!(phase(Duration::from_millis(900), true).1.is_none());
    assert_eq!(
        phase(Duration::from_millis(4000), false).1,
        Some(Duration::from_millis(600))
    );
}
