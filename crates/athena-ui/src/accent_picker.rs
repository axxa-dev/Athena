//! A local draft: dragging only redraws the sample. Applying saves one change through the usual backend.
use crate::{
    Accent,
    screens::{Kind, body, mono, pill_sized},
    theme::{Hsla, Palette, with_accent},
};
use freya::prelude::*;

const RADIUS: f32 = 88.;

#[derive(PartialEq)]
pub(crate) struct AccentPicker {
    pub selected: Accent,
    pub palette: Palette,
    pub dark: bool,
    pub apply: EventHandler<Accent>,
}

fn at(mut value: Hsla, x: f32, y: f32) -> Hsla {
    let distance = x.hypot(y);
    if distance > 0.5 {
        value.h = x.atan2(-y).to_degrees().round().rem_euclid(360.) as u16;
    }
    value.s = (distance / RADIUS * 100.).round().min(100.) as u8;
    value
}

fn spectrum() -> ConicGradient {
    (0..=6).fold(ConicGradient::new(), |gradient, step| {
        let hue = Hsla {
            h: step * 60 % 360,
            s: 100,
            l: 50,
            a: 100,
        };
        gradient.stop((hue.rgb(), f32::from(step) * 100. / 6.))
    })
}

fn wheel(mut draft: State<Hsla>, value: Hsla, mut origin: State<Option<(f64, f64)>>) -> Rect {
    let (sin, cos) = f32::from(value.h).to_radians().sin_cos();
    let distance = RADIUS * f32::from(value.s) / 100.;
    let grey = (128, 128, 128);
    let dot = rect()
        .position(
            Position::new_absolute()
                .left(RADIUS + distance * sin - 9.)
                .top(RADIUS - distance * cos - 9.),
        )
        .width(Size::px(18.))
        .height(Size::px(18.))
        .corner_radius(9.)
        .background(Hsla { l: 50, ..value }.rgb())
        .border(Border::new().fill(Color::WHITE).width(3.))
        .border(
            Border::new()
                .fill(Color::BLACK)
                .width(1.)
                .alignment(BorderAlignment::Outer),
        );
    rect()
        .width(Size::px(2. * RADIUS))
        .a11y_role(AccessibilityRole::Group)
        .height(Size::px(2. * RADIUS))
        .corner_radius(RADIUS)
        .background(spectrum())
        .a11y_alt("Hue and saturation")
        .on_pointer_down(move |e: Event<PointerEventData>| {
            if !e.data().is_primary() || origin.peek().is_some() {
                return;
            }
            let local = e.element_location();
            let (x, y) = (local.x as f32 - RADIUS, local.y as f32 - RADIUS);
            if x.hypot(y) > RADIUS {
                return;
            }
            e.stop_propagation();
            let global = e.global_location();
            origin.set(Some((global.x - f64::from(x), global.y - f64::from(y))));
            let next = at(*draft.peek(), x, y);
            draft.set_if_modified(next);
        })
        .on_global_pointer_move(move |e: Event<PointerEventData>| {
            let Some((x, y)) = *origin.peek() else { return };
            if !e.data().is_primary() {
                return;
            }
            let global = e.global_location();
            let next = at(*draft.peek(), (global.x - x) as f32, (global.y - y) as f32);
            draft.set_if_modified(next);
        })
        .on_global_pointer_up(move |_| origin.set_if_modified(None))
        .on_touch_cancel(move |_| origin.set_if_modified(None))
        .child(
            rect().expanded().corner_radius(RADIUS).background(
                RadialGradient::new()
                    .stop((grey, 0.))
                    .stop(((128, 128, 128, 0.0), 100.)),
            ),
        )
        .child(dot)
}

impl Component for AccentPicker {
    fn render(&self) -> impl IntoElement {
        let editing = use_state(|| false);
        let mut draft = use_state(|| Hsla::from_rgb(self.palette.accent));
        let origin = use_state(|| None::<(f64, f64)>);
        let p = self.palette;
        let selected = self.selected;
        let sample = if matches!(selected, Accent::Custom(_)) {
            rect().background(p.accent)
        } else {
            rect().background(spectrum())
        };
        let trigger = rect().width(Size::fill()).child(
            rect()
                .horizontal()
                .spacing(10.)
                .cross_align(Alignment::center())
                .child(
                    sample
                        .width(Size::px(26.))
                        .height(Size::px(26.))
                        .corner_radius(13.)
                        .border(Border::new().fill(p.border).width(1.)),
                )
                .child(pill_sized(
                    &p,
                    "Custom color",
                    Kind::Quiet,
                    42.,
                    15.,
                    move || {
                        let (mut draft, mut editing) = (draft, editing);
                        draft.set(match selected {
                            Accent::Custom(value) => value,
                            _ => Hsla::from_rgb(p.accent),
                        });
                        editing.set(true);
                    },
                )),
        );
        if !editing() {
            return trigger;
        }
        let value = draft();
        let preview = with_accent(p, self.dark, Accent::Custom(value));
        let apply = self.apply.clone();
        let close = move || {
            let (mut origin, mut editing) = (origin, editing);
            origin.set(None);
            editing.set(false);
        };
        let mut panel = rect()
            .width(Size::fill())
            .spacing(12.)
            .child(
                rect()
                    .width(Size::fill())
                    .center()
                    .padding(10.)
                    .child(wheel(draft, value, origin)),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(42.))
                    .center()
                    .corner_radius(12.)
                    .background(preview.accent)
                    .border(Border::new().fill(p.border).width(1.))
                    .child(mono(
                        format!("{}°  {}%  {}%  {}%", value.h, value.s, value.l, value.a),
                        preview.accent_ink,
                        14.,
                    )),
            );
        type Setter = fn(&mut Hsla, u16);
        let channels: [(&str, u16, &str, Setter); 4] = [
            ("Hue", value.h, "°", |v, n| v.h = n),
            ("Saturation", u16::from(value.s), "%", |v, n| v.s = n as u8),
            ("Lightness", u16::from(value.l), "%", |v, n| v.l = n as u8),
            ("Opacity", u16::from(value.a), "%", |v, n| v.a = n as u8),
        ];
        for (name, amount, unit, set) in channels {
            let scale = if unit == "°" { 359. / 100. } else { 1. };
            panel = panel.child(
                rect()
                    .width(Size::fill())
                    .spacing(5.)
                    .child(body(&p, format!("{name}  {amount}{unit}")))
                    .child(
                        Slider::new(move |percent: f64| {
                            let mut next = *draft.peek();
                            set(&mut next, (percent * scale).round() as u16);
                            draft.set_if_modified(next);
                        })
                        .value(f64::from(amount) / scale)
                        .scroll_enabled(false),
                    ),
            );
        }
        let actions = rect()
            .horizontal()
            .spacing(10.)
            .child(pill_sized(&p, "Cancel", Kind::Quiet, 44., 16., close))
            .child(pill_sized(
                &preview,
                "Apply",
                Kind::Primary,
                44.,
                18.,
                move || {
                    apply.call(Accent::Custom(value));
                    close();
                },
            ));
        let dialog = rect()
            .width(Size::window_percent(92.))
            .max_width(Size::px(380.))
            .height(Size::window_percent(88.))
            .max_height(Size::px(620.))
            .padding(16.)
            .spacing(10.)
            .content(Content::flex())
            .corner_radius(20.)
            .background(p.surface)
            .border(Border::new().fill(p.border).width(1.))
            .a11y_role(AccessibilityRole::Dialog)
            .on_press(|e: Event<PressEventData>| e.stop_propagation())
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) {
                    close();
                }
            })
            .child(crate::screens::kicker(&p, "Custom accent"))
            .child(ScrollView::new().height(Size::flex(1.)).child(panel))
            .child(actions);
        let (r, g, b) = p.background;
        trigger.child(
            rect()
                .layer(Layer::Overlay)
                .position(Position::new_global())
                // A gesture on the palette must not lift the card or turn the page behind it.
                .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
                .child(PopupBackground::new(
                    dialog.into(),
                    move |_| close(),
                    Color::from_argb(150, r / 3, g / 3, b / 3),
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_is_local_until_apply_and_cancel_discards_it() {
        use freya_testing::prelude::*;
        use std::{cell::Cell, rc::Rc, time::Duration};
        let result = Rc::new(Cell::new(None));
        let target = result.clone();
        let (mut runner, ()) = TestingRunner::new(
            move || {
                let target = target.clone();
                let palette = with_accent(crate::theme::BLACK, true, Accent::Coral);
                rect()
                    .expanded()
                    .background(palette.surface)
                    .padding(16.)
                    .child(AccentPicker {
                        selected: Accent::Coral,
                        palette,
                        dark: true,
                        apply: EventHandler::new(move |value| target.set(Some(value))),
                    })
                    .child(label().text("Next control"))
            },
            (360., 680.).into(),
            |_| {},
            1.,
        );
        let settle = |runner: &mut TestingRunner| {
            runner.poll_n(Duration::from_millis(10), 5);
            runner.sync_and_update();
        };
        let press = |runner: &mut TestingRunner, text: &str| {
            let point = runner
                .find(|node, _| (node.text().as_deref() == Some(text)).then(|| node.center()))
                .unwrap();
            runner.click_at((point.x, point.y));
            settle(runner);
        };
        let wheel_center = |runner: &TestingRunner| {
            runner
                .query(&find::role_and_name(
                    AccessibilityRole::Group,
                    "Hue and saturation",
                ))
                .get()
                .center()
        };
        let next = |r: &TestingRunner| r.query(&find::text("Next control")).get().center();
        settle(&mut runner);
        let initial = next(&runner);
        press(&mut runner, "Custom color");
        assert_eq!(next(&runner), initial);
        let point = wheel_center(&runner);
        runner.click_at((point.x + 44., point.y));
        settle(&mut runner);
        press(&mut runner, "Cancel");
        assert_eq!(result.get(), None);
        assert_eq!(next(&runner), initial);
        press(&mut runner, "Custom color");
        runner.click_at((3., 250.));
        settle(&mut runner);
        assert_eq!(
            runner.query(&find::role(AccessibilityRole::Dialog)).count(),
            0
        );
        assert_eq!(result.get(), None);
        press(&mut runner, "Custom color");
        let point = wheel_center(&runner);
        runner.click_at((point.x - 44., point.y));
        settle(&mut runner);
        press(&mut runner, "Apply");
        assert_eq!(next(&runner), initial);
        let Some(Accent::Custom(value)) = result.get() else {
            panic!("no custom color")
        };
        assert_eq!((value.h, value.s), (270, 50));
    }

    #[test]
    fn wheel_sets_hue_and_saturation_without_resetting_lightness_or_opacity() {
        let value = Hsla {
            h: 78,
            s: 100,
            l: 36,
            a: 42,
        };
        assert_eq!(at(value, 0., 0.), Hsla { s: 0, ..value });
        assert_eq!(
            at(value, RADIUS / 2., 0.),
            Hsla {
                h: 90,
                s: 50,
                ..value
            }
        );
        assert_eq!(at(value, 0., -RADIUS * 2.), Hsla { h: 0, ..value });
        assert_eq!(at(value, -RADIUS, 0.).h, 270);
    }
}
