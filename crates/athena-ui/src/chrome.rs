//! The computer's window has no frame from the system, as Peersus's has none: its own title bar, which moves it (a double
//! press maximises it), its own buttons, its own rounded corners, and grips along its edges that resize it.
use crate::theme::{Palette, tint};
use freya::{icons::lucide, prelude::*, winit::window::ResizeDirection};

/// The corners' radius while the window is not maximised.
pub const WINDOW_RADIUS: f32 = 14.;
/// The title bar's height.
pub const BAR_HEIGHT: f32 = 40.;
/// The window buttons' size.
const DOT: f32 = 22.;

#[derive(Clone, Copy, PartialEq)]
enum Dot {
    Minimise,
    Maximise,
    Close,
}

/// Whether the window is maximised now, asked again on each resize and never by polling (maximising always resizes).
pub fn use_maximised() -> State<bool> {
    let mut maximised = use_state(|| false);
    let size = *Platform::get().current_window().root_size.read();
    use_side_effect_with_deps(&size, move |_| {
        Platform::get().with_window(Platform::window_id(), move |window| {
            maximised.set_if_modified(window.is_maximized());
        });
    });
    maximised
}

fn sk((r, g, b): (u8, u8, u8)) -> Color {
    Color::from_rgb(r, g, b)
}

/// One window button: a disc in the colour of what it does, its mark drawn on it.
#[derive(PartialEq)]
struct WindowDot {
    dot: Dot,
    palette: Palette,
    maximised: bool,
}

impl Component for WindowDot {
    fn render(&self) -> impl IntoElement {
        let p = self.palette;
        let action = self.dot;
        let (ground, icon, label): (_, fn() -> Bytes, _) = match action {
            Dot::Minimise => (p.attention, lucide::minus, "Minimise window"),
            Dot::Maximise if self.maximised => (p.accent, lucide::minimize_2, "Restore window"),
            Dot::Maximise => (p.accent, lucide::maximize_2, "Maximise window"),
            Dot::Close => (p.danger, lucide::x, "Close window"),
        };
        let mut hovered = use_state(|| false);
        let fill = if hovered() {
            tint(ground, p.background, 0.25)
        } else {
            ground
        };
        rect()
            .width(Size::px(DOT))
            .height(Size::px(DOT))
            .corner_radius(DOT / 2.)
            .center()
            .background(sk(fill))
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(label)
            .on_pointer_enter(move |_| hovered.set(true))
            .on_pointer_leave(move |_| hovered.set(false))
            // The press must not start a window move from the bar under it.
            .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                let platform = Platform::get();
                platform
                    .clone()
                    .with_window(Platform::window_id(), move |window| match action {
                        Dot::Minimise => window.set_minimized(true),
                        Dot::Maximise => window.set_maximized(!window.is_maximized()),
                        Dot::Close => platform.close_window(window.id()),
                    });
            })
            .child(
                SvgViewer::new(icon())
                    .stroke(sk(crate::segments::on_accent(ground)))
                    .width(Size::px(13.))
                    .height(Size::px(13.)),
            )
    }
}

/// The title bar: the name (and what this window is, `note`, as a chip) on a strip that moves the window, and the buttons.
pub fn title_bar(p: &Palette, note: Option<&str>, maximised: bool) -> Rect {
    let mut name = rect()
        .width(Size::flex(1.))
        .height(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .spacing(10.)
        .child(
            rect()
                .width(Size::px(30.))
                .height(Size::px(30.))
                .corner_radius(7.)
                .overflow(Overflow::Clip)
                .child(
                    ImageViewer::new((
                        "athena-title-icon",
                        include_bytes!("../../../assets/valkyrie-launcher.png"),
                    ))
                    .width(Size::px(30.))
                    .height(Size::px(30.)),
                ),
        )
        .child(
            label()
                .text("Athena")
                .color(sk(p.text))
                .font_size(14.)
                .font_weight(FontWeight::BOLD),
        );
    if let Some(note) = note {
        name = name.child(
            rect()
                .padding((3., 9.))
                .corner_radius(9.)
                .background(sk(tint(p.attention, p.surface, 0.18)))
                .child(
                    label()
                        .text(note.to_owned())
                        .color(sk(p.attention))
                        .font_size(11.)
                        .font_weight(FontWeight::BOLD),
                ),
        );
    }
    rect()
        .width(Size::fill())
        .height(Size::px(BAR_HEIGHT))
        .padding((0., 10., 0., 14.))
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .background(sk(p.surface))
        .border(
            Border::new()
                .fill(sk(p.border))
                .width(BorderWidth {
                    bottom: 1.,
                    ..Default::default()
                })
                .alignment(BorderAlignment::Inner),
        )
        .child(name.window_drag())
        .child(
            rect()
                .horizontal()
                .spacing(8.)
                .child(WindowDot {
                    dot: Dot::Minimise,
                    palette: *p,
                    maximised,
                })
                .child(WindowDot {
                    dot: Dot::Maximise,
                    palette: *p,
                    maximised,
                })
                .child(WindowDot {
                    dot: Dot::Close,
                    palette: *p,
                    maximised,
                }),
        )
}

/// Grips along the edges and corners of a window `width` by `height` that start the system's own resize.
pub fn resize_zones(width: f32, height: f32) -> Rect {
    const EDGE: f32 = 6.;
    const CORNER: f32 = 16.;
    let zone =
        |direction: ResizeDirection, cursor: CursorIcon, position: Position, w: f32, h: f32| {
            rect()
                .position(position)
                .width(Size::px(w.max(0.)))
                .height(Size::px(h.max(0.)))
                .cursor(cursor)
                // An exactly transparent ground lets presses through to what is under it.
                .background(Color::from_rgb(0, 0, 0).with_a(1))
                .on_pointer_down(move |e: Event<PointerEventData>| {
                    if e.button() != Some(MouseButton::Left) {
                        return;
                    }
                    e.stop_propagation();
                    Platform::get().with_window(Platform::window_id(), move |window| {
                        if window.is_resizable() && !window.is_maximized() {
                            let _ = window.drag_resize_window(direction);
                        }
                    });
                })
        };
    let at = Position::new_absolute;
    rect()
        .position(at().top(0.).left(0.))
        .width(Size::px(width))
        .height(Size::px(height))
        .layer(Layer::Overlay)
        .child(zone(
            ResizeDirection::North,
            CursorIcon::NResize,
            at().top(0.).left(CORNER),
            width - CORNER * 2.,
            EDGE,
        ))
        .child(zone(
            ResizeDirection::South,
            CursorIcon::SResize,
            at().bottom(0.).left(CORNER),
            width - CORNER * 2.,
            EDGE,
        ))
        .child(zone(
            ResizeDirection::West,
            CursorIcon::WResize,
            at().top(CORNER).left(0.),
            EDGE,
            height - CORNER * 2.,
        ))
        .child(zone(
            ResizeDirection::East,
            CursorIcon::EResize,
            at().top(CORNER).right(0.),
            EDGE,
            height - CORNER * 2.,
        ))
        .child(zone(
            ResizeDirection::NorthWest,
            CursorIcon::NwResize,
            at().top(0.).left(0.),
            CORNER,
            CORNER,
        ))
        .child(zone(
            ResizeDirection::NorthEast,
            CursorIcon::NeResize,
            at().top(0.).right(0.),
            CORNER,
            CORNER,
        ))
        .child(zone(
            ResizeDirection::SouthWest,
            CursorIcon::SwResize,
            at().bottom(0.).left(0.),
            CORNER,
            CORNER,
        ))
        .child(zone(
            ResizeDirection::SouthEast,
            CursorIcon::SeResize,
            at().bottom(0.).right(0.),
            CORNER,
            CORNER,
        ))
}
