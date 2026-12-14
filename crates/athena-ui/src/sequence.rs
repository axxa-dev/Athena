//! The pad a pairing is completed on: the five numbers this screen shows, in its own order, which the person taps in an order
//! they choose. The same order is tapped on the other device; only then are the two paired. A sequence cannot be tapped by
//! accident the way an "allow" button can, and a device answering in place of the real one shows other numbers.
use crate::{
    screens::{Kind, pill_sized},
    theme::{Palette, tint},
};
use freya::prelude::*;

/// What the pad tells: the five numbers in the order tapped, or none when the person cancelled.
#[derive(Clone, PartialEq)]
pub(crate) struct SequencePad {
    pub numbers: Vec<u8>,
    pub palette: Palette,
    pub on_done: EventHandler<Option<Vec<u8>>>,
}

impl Component for SequencePad {
    fn render(&self) -> impl IntoElement {
        let p = self.palette;
        // Kept per set of numbers: a new pairing starts with nothing tapped.
        let mut tapped = use_state(Vec::<u8>::new);
        let mut shown_for = use_state(|| self.numbers.clone());
        if *shown_for.peek() != self.numbers {
            shown_for.set(self.numbers.clone());
            tapped.set(Vec::new());
        }
        let done = self.on_done.clone();
        // The five share the row: as wide as it allows, never wider than a comfortable key, so a narrow phone fits them all.
        let mut keys = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(8.);
        for number in self.numbers.iter().copied() {
            let used = tapped.read().contains(&number);
            let total = self.numbers.len();
            let done = done.clone();
            keys = keys.child(
                rect()
                    .width(Size::flex(1.))
                    .max_width(Size::px(64.))
                    .height(Size::px(52.))
                    .center()
                    .corner_radius(14.)
                    .background(if used {
                        tint(p.accent, p.surface, 0.2)
                    } else {
                        p.surface
                    })
                    .border(
                        Border::new()
                            .fill(if used { p.border } else { p.accent })
                            .width(1.5)
                            .alignment(BorderAlignment::Inner),
                    )
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(number.to_string())
                    .on_press(move |_| {
                        if tapped.peek().contains(&number) {
                            return;
                        }
                        tapped.write().push(number);
                        if tapped.peek().len() == total {
                            done.call(Some(tapped.peek().clone()));
                        }
                    })
                    .child(
                        label()
                            .text(number.to_string())
                            .color(if used { p.muted } else { p.text })
                            .font_size(20.)
                            .font_weight(FontWeight::BOLD),
                    ),
            );
        }
        let sequence: Vec<String> = tapped.read().iter().map(u8::to_string).collect();
        let shown = if sequence.is_empty() {
            "Your sequence: tap the numbers".to_owned()
        } else {
            format!("Your sequence: {}", sequence.join("  "))
        };
        let cancel = {
            let done = done.clone();
            move || done.call(None)
        };
        let clear = move || {
            let mut tapped = tapped;
            tapped.set(Vec::new());
        };
        rect()
            .width(Size::fill())
            .spacing(10.)
            .child(keys)
            .child(
                label()
                    .text(shown)
                    .color(p.text)
                    .font_size(14.)
                    .font_family("monospace"),
            )
            .child(
                rect()
                    .horizontal()
                    .spacing(8.)
                    .child(pill_sized(&p, "Start over", Kind::Quiet, 36., 14., clear))
                    .child(pill_sized(&p, "Cancel", Kind::Danger, 36., 14., cancel)),
            )
    }
}
