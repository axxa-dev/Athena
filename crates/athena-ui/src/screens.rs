//! The four pages and the parts they are made of. Each page is a function of the shared context: it asks the backend
//! what to show at the moment it is drawn and keeps nothing of its own.
use crate::{
    Accent, AccessSort, AccessTab, ActivityRow, Allow, AppRequest, AppRow, Appearance, BatteryUse,
    Ctx, DeviceRequest, DeviceRow, Face, Flag, Motion, NetworkChoices, Side, StartMethod, Tone,
    about,
    arrange::cards_page,
    field, held_words,
    layout::Page,
    matches_search,
    segments::{Follow, Pace, Segments, on_accent},
    slime_switch::{self, SlimeSwitch, SwitchOption},
    support::Support,
    theme::{BLACK, LIGHT, Palette, Rgb, tint, with_accent},
};
use freya::{icons::lucide, prelude::*};
use std::rc::Rc;

/// A page's padding below the top inset (see `Ctx::top_inset`), right, bottom and left.
const PAGE_PADDING: (f32, f32, f32) = (16., 20., 16.);

// ---- parts -------------------------------------------------------------------------------------------------------------

pub(crate) fn card(p: &Palette) -> Rect {
    rect()
        .width(Size::fill())
        .padding(16.)
        .spacing(12.)
        .corner_radius(20.)
        .background(p.surface)
        .border(
            Border::new()
                .fill(p.border)
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
}

pub(crate) fn kicker(p: &Palette, words: &str) -> Label {
    label()
        .text(words.to_uppercase())
        .color(p.muted)
        .font_size(11.)
        .font_weight(FontWeight::BOLD)
}

pub(crate) fn body(p: &Palette, words: impl Into<String>) -> Label {
    label().text(words.into()).color(p.muted).font_size(14.)
}

pub(crate) fn mono(words: impl Into<String>, ink: Rgb, size: f32) -> Label {
    label()
        .text(words.into())
        .color(ink)
        .font_size(size)
        .font_family("monospace")
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// The one thing to do on a page.
    Primary,
    Quiet,
    Danger,
}

/// A button as big as a thumb, drawn from the palette: the toolkit's own button would carry its own padding and colours.
pub(crate) fn pill(p: &Palette, words: &str, kind: Kind, on_press: impl Fn() + 'static) -> Rect {
    pill_sized(p, words, kind, 48., 20., on_press)
}

pub(crate) fn pill_sized(
    p: &Palette,
    words: &str,
    kind: Kind,
    height: f32,
    pad: f32,
    on_press: impl Fn() + 'static,
) -> Rect {
    let (ground, ink, edge) = match kind {
        Kind::Primary => (p.accent, p.accent_ink, p.accent),
        Kind::Quiet => (p.raised, p.text, p.border),
        Kind::Danger => (p.raised, p.danger, p.border),
    };
    rect()
        .height(Size::px(height))
        .padding((0., pad))
        .center()
        .corner_radius(14.)
        .background(ground)
        .border(
            Border::new()
                .fill(edge)
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(words.to_owned())
        .on_press(move |_| on_press())
        .child(
            label()
                .text(words.to_owned())
                .color(ink)
                .font_size(15.)
                .font_weight(FontWeight::BOLD)
                .max_lines(1),
        )
}

pub(crate) fn chip(p: &Palette, words: &str, ink: Rgb) -> Rect {
    rect()
        .padding((4., 10.))
        .corner_radius(10.)
        .background(tint(ink, p.surface, 0.14))
        .child(
            label()
                .text(words.to_owned())
                .color(ink)
                .font_size(12.)
                .font_weight(FontWeight::BOLD)
                .max_lines(1),
        )
}

fn dot(ink: Rgb) -> Rect {
    rect()
        .width(Size::px(10.))
        .height(Size::px(10.))
        .corner_radius(5.)
        .background(ink)
}

/// A long key in groups of eight, two lines of four groups, so a person can compare it by eye with another screen.
pub(crate) fn key_block(p: &Palette, key: &str) -> Rect {
    let groups: Vec<String> = key
        .as_bytes()
        .chunks(8)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect();
    let mut block = rect().spacing(4.);
    for line in groups.chunks(2) {
        block = block.child(mono(line.join(" "), p.text, 13.));
    }
    block
}

/// A page's column. It carries no heading of its own: the rail below names the page already. What a press answered with
/// floats over it (`notices.rs`) and never pushes it down.
pub(crate) fn page(ctx: &Ctx) -> Rect {
    rect().width(Size::fill()).spacing(14.).padding((
        ctx.top_inset,
        PAGE_PADDING.0,
        PAGE_PADDING.1,
        PAGE_PADDING.2,
    ))
}

fn copy_button(ctx: &Ctx, words: &str, text: String, said: &'static str) -> Rect {
    let ctx2 = ctx.clone();
    pill(&ctx.palette, words, Kind::Quiet, move || {
        ctx2.say(ctx2.link.0.copy(&text).map(|()| said.to_owned()));
    })
}

// ---- Connect -----------------------------------------------------------------------------------------------------------

pub(crate) fn connect(ctx: &Ctx) -> Element {
    cards_page(ctx, Page::Connect)
}

/// The host: whether a paired device can reach this one now, and, while it is on, how. It is on whenever Athena runs; it is
/// turned off only on purpose (see [`host_switch`]), here on a computer, whose page this is, and under Background on a phone.
pub(crate) fn host_card(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let on = backend.host_on();
    let computer = backend.is_computer();
    let mut screen = rect().width(Size::fill()).spacing(14.);

    let mut status = card(p)
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(10.)
                .child(dot(if on { p.accent } else { p.danger }))
                .child(
                    label()
                        .text(if on { "Host is on" } else { "Host is off" })
                        .color(p.text)
                        .font_size(18.)
                        .font_weight(FontWeight::BOLD),
                ),
        )
        .child(body(
            p,
            match (computer, on) {
                (false, true) => {
                    "Paired devices reach this phone while Athena runs, also with the window closed when it keeps running \
                     in the background. Turn it off under Device, Background, in an emergency."
                }
                (false, false) => {
                    "It was turned off, so nothing can reach this phone. It stays off, also when Athena starts again, \
                     until you turn it on."
                }
                (true, true) => {
                    "Devices beside this computer can ask to pair. A paired phone or computer runs commands here as \
                     you, as ssh does, from anywhere, until either side unpairs."
                }
                (true, false) => {
                    "It was turned off, so nothing can reach this computer. It stays off, also when Athena starts again, \
                     until you turn it on."
                }
            },
        ));
    // A phone's host outlives the window only as long as the system lets it. Said here, where the person reads that it is
    // on, when that is not what the system was told; the choice itself is under Background.
    if on && let Some(battery) = backend.battery_use().filter(|battery| !battery.holds()) {
        status = status.child(battery_row(ctx, battery, p.attention));
    }
    // What the system did whatever it was told: the host was on and could not be reached.
    if on && let Some(longest) = backend.held_still() {
        status = status.child(held_row(ctx, longest, p.attention));
    }
    // A phone's emergency switch is in its settings (Background); turning the host back on is here as well, where the
    // person sees that it is off.
    if computer || !on {
        status = status.child(host_switch(ctx, on));
    }
    screen = screen.child(status);

    if on && backend.is_computer() {
        let endpoints = backend.endpoints();
        if !endpoints.is_empty() {
            let mut row = rect()
                .horizontal()
                .spacing(8.)
                .content(Content::wrap_spacing(8.));
            for endpoint in endpoints {
                row = row.child(chip(p, &endpoint, p.muted));
            }
            screen = screen.child(card(p).child(kicker(p, "Listening on")).child(row));
        }
    } else if on {
        let code = backend.connect_code();
        let endpoints = backend.endpoints();
        let mut how = card(p).child(kicker(p, "On your computer")).child(body(
            p,
            "Beside this phone, on the same network: in Athena's window it shows under Devices, press Pair. From a \
             terminal, run this. Both screens then show five numbers to tap in the same order.",
        ));
        if let Some(code) = code {
            let command = format!("athena pair {code}");
            how = how
                .child(
                    rect()
                        .width(Size::fill())
                        .padding(12.)
                        .corner_radius(12.)
                        .background(p.background)
                        .child(mono(command.clone(), p.text, 12.)),
                )
                .child(copy_button(ctx, "Copy command", command, "Command copied."));
        }
        if endpoints.is_empty() {
            how = how.child(
                label()
                    .text("This phone has no network address yet. Join a Wi-Fi network.")
                    .color(p.attention)
                    .font_size(13.),
            );
        } else {
            let mut row = rect()
                .horizontal()
                .spacing(8.)
                .content(Content::wrap_spacing(8.));
            for endpoint in endpoints {
                row = row.child(chip(p, &endpoint, p.muted));
            }
            how = how.child(row);
        }
        screen = screen.child(how);
    }
    screen
}

// ---- Access ------------------------------------------------------------------------------------------------------------

/// A question for a person: someone asked and was refused. Who it is, what answering allows and how long are the same for
/// every kind of party; what `who` shows, and what `allow` and `dismiss` do, are the kind's own.
fn request_card(
    ctx: &Ctx,
    heading: &str,
    advice: &str,
    who: Rect,
    allow: impl Fn(Allow) -> Result<(), String> + 'static,
    dismiss: impl Fn() + 'static,
) -> Rect {
    let p = &ctx.palette;
    let allow_for = ctx.allow_for;
    let choice = {
        let mut state = ctx.allow_for;
        Segments {
            options: vec![
                ("hour".to_owned(), "1 hour".to_owned()),
                ("always".to_owned(), "Always".to_owned()),
            ],
            chosen: allow_for.read().clone(),
            enabled: true,
            fill: true,
            ink: None,
            palette: *p,
            reduced_motion: ctx.reduced_motion,
            on_select: EventHandler::new(move |id: String| state.set(id)),
        }
    };
    let allow = {
        let ctx = ctx.clone();
        pill(p, "Allow", Kind::Primary, move || {
            let how = if ctx.allow_for.peek().as_str() == "always" {
                Allow::Always
            } else {
                Allow::OneHour
            };
            let words = match how {
                Allow::OneHour => "Allowed for 1 hour.",
                Allow::Always => "Allowed until you revoke it.",
            };
            ctx.say(allow(how).map(|()| words.to_owned()));
        })
    };
    let dismiss = {
        let ctx = ctx.clone();
        pill(p, "Dismiss", Kind::Quiet, move || {
            dismiss();
            ctx.say(Ok("Request dismissed.".to_owned()));
        })
    };
    card(p)
        .border(
            Border::new()
                .fill(tint(p.attention, p.surface, 0.55))
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(8.)
                .child(dot(p.attention))
                .child(
                    label()
                        .text(heading.to_owned())
                        .color(p.text)
                        .font_size(16.)
                        .font_weight(FontWeight::BOLD),
                ),
        )
        .child(body(p, advice))
        .child(who)
        .child(kicker(p, "Allow for"))
        .child(choice)
        .child(
            rect()
                .horizontal()
                .spacing(10.)
                .content(Content::flex())
                .child(rect().width(Size::flex(1.)).child(allow))
                .child(rect().width(Size::flex(1.)).child(dismiss)),
        )
}

/// A device beside this phone asks to pair: the five numbers, and the pad the person taps them on. Nothing is allowed by a
/// press alone: the person taps, here, the sequence they tapped on the other device.
pub(crate) fn device_request_card(ctx: &Ctx, request: &DeviceRequest) -> Rect {
    let p = &ctx.palette;
    let on_done = {
        let ctx = ctx.clone();
        let id = request.id.clone();
        EventHandler::new(move |sequence: Option<Vec<u8>>| {
            let words = if sequence.is_some() {
                "Paired when the sequence is the same on the other device."
            } else {
                "Pairing cancelled."
            };
            ctx.say(
                ctx.link
                    .0
                    .answer_pairing(&id, sequence)
                    .map(|()| words.to_owned()),
            );
        })
    };
    let name = request
        .name
        .clone()
        .unwrap_or_else(|| "A device".to_owned());
    card(p)
        .border(
            Border::new()
                .fill(tint(p.attention, p.surface, 0.55))
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(8.)
                .child(dot(p.attention))
                .child(
                    label()
                        .text("A device asks to pair")
                        .color(p.text)
                        .font_size(16.)
                        .font_weight(FontWeight::BOLD),
                ),
        )
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(12.)
                .child(face_avatar(p, &request.key, request.face.as_ref(), 44.))
                .child(crate::sliding_line::scroll(
                    label()
                        .text(format!("\u{201c}{name}\u{201d}"))
                        .color(p.text)
                        .font_size(16.)
                        .font_weight(FontWeight::BOLD),
                )),
        )
        .child(body(
            p,
            if ctx.link.0.is_computer() {
                "Its screen shows the same five numbers in another order. Tap them here in the order you tapped them there. \
                 Numbers that are not on its screen mean another device is answering in its place: cancel. Once paired, it \
                 may run commands on this computer as you until either side unpairs."
            } else {
                "Its screen shows the same five numbers in another order. Tap them here in the order you tapped them there. \
                 Numbers that are not on its screen mean another device is answering in its place: cancel. Once paired, it \
                 may use this phone's ADB until either side unpairs."
            },
        ))
        .child(crate::sequence::SequencePad {
            numbers: request.numbers.clone(),
            palette: *p,
            on_done,
        })
}

fn app_request_card(ctx: &Ctx, request: &AppRequest) -> Rect {
    let p = &ctx.palette;
    let (allow_id, dismiss_id) = (request.id.clone(), request.id.clone());
    let (allow_ctx, dismiss_ctx) = (ctx.clone(), ctx.clone());
    let icon = ctx
        .link
        .0
        .app_icon(&request.package)
        .map(|png| (request.package.clone(), png));
    let mut who = rect()
        .width(Size::fill())
        .padding(12.)
        .spacing(4.)
        .corner_radius(12.)
        .background(p.background)
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(10.)
                .child(avatar(
                    p,
                    request
                        .label
                        .chars()
                        .take(2)
                        .collect::<String>()
                        .to_uppercase(),
                    icon,
                ))
                .child(
                    label()
                        .text(request.label.clone())
                        .color(p.text)
                        .font_size(15.)
                        .font_weight(FontWeight::BOLD),
                ),
        )
        .child(mono(request.package.clone(), p.muted, 12.))
        .child(mono(format!("signed {}", request.signed_by), p.muted, 12.))
        .child(api_badges(p, &request.apis));
    if !request.place.is_empty() {
        who = who.child(body(p, request.place.clone()).font_size(12.));
    }
    request_card(
        ctx,
        "An app wants to use the privileged service",
        "It would act with the power of the shell on this phone. Allow only an app you installed for that.",
        who,
        move |how| allow_ctx.link.0.allow_app(&allow_id, how),
        move || dismiss_ctx.link.0.dismiss_app(&dismiss_id),
    )
}

/// How an app asks: one chip for each API it is written for ("via Shizuku", "via Stellar", "via Athena").
fn api_badges(p: &Palette, apis: &[String]) -> Rect {
    let mut row = rect().horizontal().spacing(6.);
    for api in apis {
        row = row.child(chip(p, &format!("via {api}"), p.accent));
    }
    row
}

/// Who a row or a request is, at a glance: an app's own launcher icon when the system gives it, otherwise the first letters
/// of its name (or of a computer's key) on a disc.
fn avatar(p: &Palette, mark: String, icon: Option<(String, bytes::Bytes)>) -> Element {
    match icon {
        Some((package, png)) => rect()
            .width(Size::px(44.))
            .height(Size::px(44.))
            .corner_radius(12.)
            .overflow(Overflow::Clip)
            .child(
                ImageViewer::new((package, png))
                    .width(Size::px(44.))
                    .height(Size::px(44.)),
            )
            .into(),
        None => rect()
            .width(Size::px(44.))
            .height(Size::px(44.))
            .center()
            .corner_radius(22.)
            .background(p.raised)
            .child(mono(mark, p.accent, 14.))
            .into(),
    }
}

/// A device's face on a disc `size` across, or the first letters of its key when it sent none.
pub(crate) fn face_avatar(p: &Palette, key: &str, face: Option<&Face>, size: f32) -> Element {
    let Some(face) = face else {
        return rect()
            .width(Size::px(size))
            .height(Size::px(size))
            .center()
            .corner_radius(size / 2.)
            .background(p.raised)
            .child(mono(
                key.get(..2).unwrap_or("··").to_uppercase(),
                p.accent,
                size * 0.32,
            ))
            .into();
    };
    rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .corner_radius(size / 2.)
        .overflow(Overflow::Clip)
        .child(
            ImageViewer::new(crate::face::source(face))
                .width(Size::px(size))
                .height(Size::px(size)),
        )
        .into()
}

/// One who is allowed, with what lasts of it and the way to take it back.
#[allow(clippy::too_many_arguments)]
fn access_row(
    ctx: &Ctx,
    avatar: Element,
    name: String,
    detail: Option<String>,
    left: &str,
    always: bool,
    apis: &[String],
    revoke: impl Fn() -> Result<(), String> + 'static,
) -> Rect {
    let p = &ctx.palette;
    let revoke = {
        let ctx = ctx.clone();
        pill_sized(p, "Revoke", Kind::Danger, 40., 14., move || {
            ctx.say(revoke().map(|()| "Access revoked. Its open sessions ended.".to_owned()));
        })
    };
    let mut words = rect()
        .width(Size::flex(1.))
        .spacing(4.)
        .child(crate::sliding_line::scroll(
            label()
                .text(name)
                .color(p.text)
                .font_size(15.)
                .font_weight(FontWeight::BOLD),
        ));
    if let Some(detail) = detail {
        words = words.child(crate::sliding_line::scroll(mono(detail, p.muted, 11.)));
    }
    // How it asks, under its name; how long it lasts, on the line after, so neither is cut short on a narrow phone.
    if !apis.is_empty() {
        words = words.child(crate::sliding_line::scroll(
            label()
                .text(format!("via {}", apis.join(", ")))
                .color(p.muted)
                .font_size(12.),
        ));
    }
    let chips = chip(p, left, if always { p.accent } else { p.muted });
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(12.)
        .child(avatar)
        .child(words.child(chips))
        .child(revoke)
}

/// The devices paired with this computer, which run commands here; each can be unpaired.
pub(crate) fn guests_card(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let mut list = card(p)
        .child(kicker(p, "Paired with this computer"))
        .child(body(
            p,
            "They run commands here as you, from anywhere, until either side unpairs.",
        ));
    let guests = ctx.link.0.devices();
    if guests.is_empty() {
        list = list.child(body(
            p,
            "Nobody yet. Turn the host on, then pair from the phone or the other computer, beside this one.",
        ));
    }
    for guest in &guests {
        list = list.child(device_row(ctx, guest));
    }
    list
}

fn device_row(ctx: &Ctx, device: &DeviceRow) -> Rect {
    let id = device.id.clone();
    let link = ctx.link.clone();
    access_row(
        ctx,
        face_avatar(&ctx.palette, &device.id.0, device.face.as_ref(), 44.),
        device.who.clone(),
        None,
        &device.left,
        device.always,
        &[],
        move || link.0.revoke_device(&id),
    )
}

fn app_row(ctx: &Ctx, app: &AppRow) -> Rect {
    let id = app.id.clone();
    let link = ctx.link.clone();
    let name = if app.place.is_empty() {
        app.label.clone()
    } else {
        format!("{} · {}", app.label, app.place)
    };
    let icon = ctx
        .link
        .0
        .app_icon(&app.package)
        .map(|png| (app.package.clone(), png));
    access_row(
        ctx,
        avatar(
            &ctx.palette,
            app.label.chars().take(2).collect::<String>().to_uppercase(),
            icon,
        ),
        name,
        Some(app.package.clone()),
        &app.left,
        app.always,
        &app.apis,
        move || link.0.revoke_app(&id),
    )
}

/// The Computers / Apps switch at the foot of the Access page: the slime rests on the side the person chose, around the list
/// shown; each word carries how many are allowed and, when some wait for an answer, a badge with how many ask. The choice is
/// kept between runs.
pub(crate) fn access_switch(ctx: &Ctx) -> SlimeSwitch {
    let backend = ctx.link.0.clone();
    let tab = ctx.access_tab;
    let link = ctx.link.clone();
    SlimeSwitch {
        options: [
            SwitchOption {
                id: AccessTab::Computers.id().to_owned(),
                words: "Computers".to_owned(),
                count: backend.devices().len(),
                asking: backend.device_requests().len(),
            },
            SwitchOption {
                id: AccessTab::Apps.id().to_owned(),
                words: "Apps".to_owned(),
                count: backend.apps().len(),
                asking: backend.app_requests().len(),
            },
        ],
        chosen: tab.read().id().to_owned(),
        side: *ctx.slime_side.read(),
        palette: ctx.palette,
        reduced_motion: ctx.reduced_motion,
        on_select: EventHandler::new(move |id: String| {
            let chosen = AccessTab::from_id(&id).unwrap_or_default();
            let mut tab = tab;
            tab.set(chosen);
            // Only how the window looks: a choice that could not be kept is still shown.
            let _ = link.0.set_preference(AccessTab::PREFERENCE, chosen.id());
        }),
    }
}

/// The orders a list can be put in, as the same slime switch.
fn sort_row(ctx: &Ctx) -> Segments {
    let state = ctx.access_sort;
    let id = |sort: AccessSort| sort.name().to_owned();
    Segments {
        options: AccessSort::ALL
            .iter()
            .map(|&sort| (id(sort), sort.name().to_owned()))
            .collect(),
        chosen: id(*state.read()),
        enabled: true,
        fill: true,
        ink: None,
        palette: ctx.palette,
        reduced_motion: ctx.reduced_motion,
        on_select: EventHandler::new(move |chosen: String| {
            if let Some(sort) = AccessSort::ALL.into_iter().find(|&sort| id(sort) == chosen) {
                let mut state = state;
                state.set(sort);
            }
        }),
    }
}

pub(crate) fn access(ctx: &Ctx) -> Element {
    let shown = {
        let ctx = ctx.clone();
        Rc::new(move |id: &str| -> Element {
            access_list(&ctx, AccessTab::from_id(id).unwrap_or_default()).into()
        })
    };
    let backend = ctx.link.0.clone();
    let any = !backend.devices().is_empty() || !backend.apps().is_empty();
    // The search stays above the lists and does not move with them: what was typed holds for both tabs.
    let search = any.then(|| {
        rect().width(Size::fill()).child(
            field::field(field::Profile::SEARCH, ctx.access_search).with(|input| {
                input
                    .placeholder("Search by name, package or API…")
                    .width(Size::fill())
            }),
        )
    });
    page(ctx)
        .maybe_child(search)
        .child(Follow {
            options: AccessTab::ALL
                .iter()
                .map(|tab| tab.id().to_owned())
                .collect(),
            chosen: ctx.access_tab.read().id().to_owned(),
            reduced_motion: ctx.reduced_motion,
            content: shown,
            pace: slime_switch::PACE,
        })
        .into()
}

/// One kind's tab: its requests first, then who is allowed, in the chosen order. The other kind waits behind its tab, which
/// counts them.
fn access_list(ctx: &Ctx, tab: AccessTab) -> Rect {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let sort = *ctx.access_sort.read();
    let mut screen = rect().width(Size::fill()).spacing(14.);
    let list = match tab {
        AccessTab::Computers => {
            for request in &backend.device_requests() {
                screen = screen.child(device_request_card(ctx, request));
            }
            let query = ctx.access_search.read().clone();
            let mut devices: Vec<DeviceRow> = backend
                .devices()
                .into_iter()
                .filter(|d| matches_search(&query, &[&d.who, &d.id.0], d.always, d.seconds_left))
                .collect();
            sort.apply(
                &mut devices,
                |d| d.who.clone(),
                |d| d.seconds_left,
                |d| d.since,
            );
            let mut list = card(p)
                .child(kicker(p, "Computers"))
                .child(body(p, "They reach this phone's ADB through the tunnel."));
            if devices.is_empty() && !query.trim().is_empty() {
                list = list.child(body(p, format!("No computer matches “{}”.", query.trim())));
            } else if devices.is_empty() {
                list = list.child(body(
                    p,
                    "Nobody yet. A computer that asks appears above, and you decide.",
                ));
            } else if devices.len() > 1 {
                list = list.child(sort_row(ctx));
            }
            for device in &devices {
                list = list.child(device_row(ctx, device));
            }
            list
        }
        AccessTab::Apps => {
            for request in &backend.app_requests() {
                screen = screen.child(app_request_card(ctx, request));
            }
            let query = ctx.access_search.read().clone();
            let mut apps: Vec<AppRow> = backend
                .apps()
                .into_iter()
                .filter(|a| {
                    let apis = a.apis.join(" ");
                    matches_search(
                        &query,
                        &[&a.label, &a.package, &a.place, &apis],
                        a.always,
                        a.seconds_left,
                    )
                })
                .collect();
            sort.apply(
                &mut apps,
                |a| a.label.clone(),
                |a| a.seconds_left,
                |a| a.since,
            );
            let mut list = card(p).child(kicker(p, "Apps on this phone")).child(body(
                p,
                "They call the privileged service through the system, which tells who is calling.",
            ));
            if apps.is_empty() && !query.trim().is_empty() {
                list = list.child(body(p, format!("No app matches “{}”.", query.trim())));
            } else if apps.is_empty() {
                list = list.child(body(
                    p,
                    "No app yet. An app that asks appears above, and you decide.",
                ));
            } else if apps.len() > 1 {
                list = list.child(sort_row(ctx));
            }
            for app in &apps {
                list = list.child(app_row(ctx, app));
            }
            list
        }
    };
    screen.child(list)
}

// ---- Activity ----------------------------------------------------------------------------------------------------------

fn activity_row(p: &Palette, row: &ActivityRow) -> Rect {
    let ink = match row.tone {
        Tone::Good => p.accent,
        Tone::Warn => p.attention,
        Tone::Bad => p.danger,
    };
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(12.)
        .child(dot(ink))
        .child(
            rect()
                .width(Size::flex(1.))
                .spacing(2.)
                .child(
                    label()
                        .text(if row.count > 1 {
                            format!("{} ×{}", row.what, row.count)
                        } else {
                            row.what.clone()
                        })
                        .color(p.text)
                        .font_size(15.)
                        .font_weight(FontWeight::BOLD),
                )
                .child(body(p, row.who.clone()).font_size(13.))
                .maybe_child(
                    (!row.detail.is_empty())
                        .then(|| mono(row.detail.clone(), p.muted, 11.).max_lines(3)),
                ),
        )
        .child(label().text(row.when.clone()).color(p.muted).font_size(12.))
}

/// The Activity page's tab of the terminal on another phone; there only while this phone reaches one.
pub(crate) const TERMINAL_TAB: &str = "terminal";

/// The Activity page's tabs: Activity and Diagnostics, and Terminal while this phone reaches another.
fn activity_tabs(ctx: &Ctx) -> Vec<(String, String)> {
    let mut tabs = vec![
        ("activity".to_owned(), "Activity".to_owned()),
        ("diagnostics".to_owned(), "Diagnostics".to_owned()),
    ];
    if crate::desktop::has_terminal(ctx) {
        tabs.push((TERMINAL_TAB.to_owned(), "Terminal".to_owned()));
    }
    tabs
}

/// The tab shown: the one chosen, or Activity when the chosen one is not there now (the last other phone was forgotten).
fn activity_shown(ctx: &Ctx, tabs: &[(String, String)]) -> String {
    let chosen = ctx.activity_tab.read().clone();
    if tabs.iter().any(|(id, _)| *id == chosen) {
        chosen
    } else {
        "activity".to_owned()
    }
}

/// Whether the Activity page shows its Terminal tab now.
pub(crate) fn shows_terminal(ctx: &Ctx) -> bool {
    activity_shown(ctx, &activity_tabs(ctx)) == TERMINAL_TAB
}

/// The Activity page's switch, drawn at the foot of the page, where a thumb reaches it.
pub(crate) fn activity_switch(ctx: &Ctx) -> Segments {
    let tab = ctx.activity_tab;
    let options = activity_tabs(ctx);
    let chosen = activity_shown(ctx, &options);
    Segments {
        options,
        chosen,
        enabled: true,
        fill: true,
        ink: None,
        palette: ctx.palette,
        reduced_motion: ctx.reduced_motion,
        on_select: EventHandler::new(move |id: String| {
            let mut tab = tab;
            tab.set(id);
        }),
    }
}

/// What is under the Activity page: its switch, and above it the terminal's line while the Terminal tab is shown.
pub(crate) fn activity_footer(ctx: &Ctx) -> Element {
    let switch = activity_switch(ctx);
    let line = (switch.chosen == TERMINAL_TAB)
        .then(|| crate::desktop::terminal_line(ctx))
        .flatten();
    activity_controls(switch, line)
}

fn activity_controls(switch: Segments, line: Option<Element>) -> Element {
    // Keep Segments at the same child index: remounting it forgets where the slime came from.
    rect()
        .width(Size::fill())
        .spacing(if line.is_some() { 8. } else { 0. })
        .child(rect().width(Size::fill()).maybe_child(line))
        .child(switch)
        .into()
}

pub(crate) fn activity(ctx: &Ctx) -> Element {
    let shown = {
        let ctx = ctx.clone();
        Rc::new(move |id: &str| -> Element {
            let column = rect().width(Size::fill()).spacing(14.);
            match id {
                "diagnostics" => diagnostics_page(&ctx, column).into(),
                TERMINAL_TAB => crate::desktop::terminal_tab(&ctx, column).into(),
                _ => activity_list(&ctx, column).into(),
            }
        })
    };
    let tabs = activity_tabs(ctx);
    let chosen = activity_shown(ctx, &tabs);
    page(ctx)
        .child(Follow {
            options: tabs.into_iter().map(|(id, _)| id).collect(),
            chosen,
            reduced_motion: ctx.reduced_motion,
            content: shown,
            pace: Pace::SEGMENTS,
        })
        .into()
}

/// What reached this phone and what the apps did through Athena, newest first.
fn activity_list(ctx: &Ctx, screen: Rect) -> Rect {
    let p = &ctx.palette;
    let rows = ctx.link.0.activity();
    let mut list = card(p);
    if rows.is_empty() {
        list = list.child(body(
            p,
            "Nothing yet. Computers that connect or are refused, and what apps do through the privileged service (attach, ask, \
             run a command, call a system service, start their own service), are listed here.",
        ));
    } else {
        let ctx2 = ctx.clone();
        list = list.child(pill_sized(p, "Clear", Kind::Quiet, 36., 14., move || {
            ctx2.link.0.clear_activity();
            ctx2.say(Ok("Activity cleared.".to_owned()));
        }));
    }
    for row in &rows {
        list = list.child(activity_row(p, row));
    }
    screen.child(list)
}

/// Everything that tells why an app does not work with Athena: the service, other services beside it, the apps attached, and
/// what went wrong for them, with a report to copy.
fn diagnostics_page(ctx: &Ctx, screen: Rect) -> Rect {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let mut report: Vec<String> = vec![format!("Athena {}", env!("CARGO_PKG_VERSION"))];
    let fact = |name: &str, value: String| {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(12.)
            .child(label().text(name.to_owned()).color(p.muted).font_size(13.))
            .child(
                rect().width(Size::flex(1.)).child(
                    label()
                        .text(value)
                        .color(p.text)
                        .font_size(13.)
                        .text_align(TextAlign::End),
                ),
            )
    };
    let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();

    let mut service = card(p).spacing(8.).child(kicker(p, "Privileged service"));
    let mut facts: Vec<(&str, String)> = Vec::new();
    match backend.service() {
        Some(info) => {
            facts.push(("State", format!("running as {}", info.runs_as)));
            facts.push(("APIs", info.apis.join(", ")));
            let attached = info
                .clients
                .iter()
                .map(|client| format!("{} ({})", client.package, client.api))
                .collect::<Vec<_>>();
            facts.push((
                "Attached",
                if attached.is_empty() {
                    "none".to_owned()
                } else {
                    attached.join(", ")
                },
            ));
        }
        None => facts.push(("State", "not running".to_owned())),
    }
    if let Some(progress) = backend.start_progress() {
        facts.push(("Last start", progress));
    }
    facts.push(("Paired with wireless debugging", yes(backend.adb_paired())));
    facts.push(("Root", yes(backend.root_available())));
    if let Some(overlay) = backend.overlay_allowed() {
        facts.push(("Ask over other apps", yes(overlay)));
    }
    let rivals = backend.rivals();
    facts.push((
        "Other services running",
        if rivals.is_empty() {
            "none".to_owned()
        } else {
            rivals
                .iter()
                .map(|rival| format!("{} (pid {})", rival.name, rival.pid))
                .collect::<Vec<_>>()
                .join(", ")
        },
    ));
    let installed = backend.installed_managers();
    if !installed.is_empty() {
        facts.push(("Other managers installed", installed.join(", ")));
    }
    for (name, value) in facts {
        report.push(format!("{name}: {value}"));
        service = service.child(fact(name, value));
    }

    let problems = backend.problems();
    let mut trouble = card(p).child(kicker(p, "Problems"));
    if problems.is_empty() {
        trouble = trouble.child(body(
            p,
            "None. An app that is refused, asks for something Athena does not offer, or whose service fails is listed here.",
        ));
    }
    report.push("Problems:".to_owned());
    for row in &problems {
        report.push(format!(
            "  {} · {} · {}{} · {}",
            row.when,
            row.who,
            row.what,
            if row.detail.is_empty() {
                String::new()
            } else {
                format!(" · {}", row.detail)
            },
            if row.count > 1 {
                format!("×{}", row.count)
            } else {
                String::new()
            }
        ));
        trouble = trouble.child(activity_row(p, row));
    }
    screen.child(service).child(trouble).child(copy_button(
        ctx,
        "Copy report",
        report.join("\n"),
        "Report copied.",
    ))
}

// ---- Device ------------------------------------------------------------------------------------------------------------

/// The Device page, in the order of Peersus's settings: what this phone is, how the window looks and moves, what runs in the
/// background, then About last. The person may arrange it otherwise (see `layout.rs`).
pub(crate) fn device(ctx: &Ctx) -> Element {
    cards_page(ctx, Page::Device)
}

/// Who this device is to the other side: the name and picture it shows, its key, and the way to become a new device. All
/// changed where they stand: a press on the picture chooses another (its small cross takes it away), a press on the name
/// edits it.
pub(crate) fn identity_card(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let identity = backend.identity();
    let mut card = card(p).child(kicker(p, "Identity"));
    if let Some(name) = backend.profile_name() {
        let face = backend.profile_face();
        let pick = {
            let ctx = ctx.clone();
            move || {
                if let Err(words) = ctx.link.0.choose_profile_picture() {
                    ctx.say(Err(words));
                }
            }
        };
        let remove = face.is_some().then(|| {
            let ctx = ctx.clone();
            move || {
                ctx.say(
                    ctx.link
                        .0
                        .clear_profile_picture()
                        .map(|()| "Picture removed.".to_owned()),
                )
            }
        });
        let save = {
            let ctx = ctx.clone();
            move |name: String| {
                ctx.link.0.set_profile_name(&name).map(|()| {
                    "Name saved. The other side sees it at the next connection.".to_owned()
                })
            }
        };
        card = card.child(
            rect()
                .width(Size::fill())
                .horizontal()
                .cross_align(Alignment::center())
                .content(Content::flex())
                .spacing(14.)
                .child(picture_editor(
                    ctx,
                    &identity,
                    face.as_ref(),
                    72.,
                    pick,
                    remove,
                    state_switch(ctx.confirm_picture),
                    "Remove the picture?",
                ))
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(4.)
                        .child(name_editor(
                            ctx,
                            ctx.profile_name,
                            state_switch(ctx.editing_name),
                            &name,
                            20.,
                            save,
                        ))
                        .child(
                            body(
                                p,
                                "What the other side sees when this device connects or asks.",
                            )
                            .font_size(12.),
                        ),
                ),
        );
    }
    let reset = {
        let confirm = ctx.confirm_reset;
        move || {
            let mut confirm = confirm;
            confirm.set(true);
        }
    };
    let confirmed = {
        let ctx = ctx.clone();
        move || {
            ctx.say(ctx.link.0.reset_identity().map(|()| {
                "This device has a new identity. Every other side must allow it again.".to_owned()
            }))
        }
    };
    card.child(key_block(p, &identity))
        .child(
            rect()
                .horizontal()
                .spacing(8.)
                .child(copy_button(ctx, "Copy identity", identity.clone(), "Identity copied."))
                .child(pill(p, "Reset", Kind::Danger, reset)),
        )
        .child(confirm_popup(
            ctx,
            *ctx.confirm_reset.read(),
            {
                let confirm = ctx.confirm_reset;
                move || {
                    let mut confirm = confirm;
                    confirm.set(false);
                }
            },
            "Make a new identity?",
            "A new key makes this a new device. Everyone who allowed the old one must allow it again, and connections open \
             now end. Those this device allowed stay allowed.",
            "New identity",
            confirmed,
        ))
}

/// A picture that is changed by pressing it: a small mark at its edge says so (a plus without a picture), and a small cross
/// at its corner takes the picture away, after asking `ask`. `asking` is whether the question is open now, and how to open
/// or close it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn picture_editor(
    ctx: &Ctx,
    key: &str,
    face: Option<&Face>,
    size: f32,
    pick: impl Fn() + 'static,
    remove: Option<impl Fn() + 'static>,
    asking: (bool, Rc<dyn Fn(bool)>),
    ask: &'static str,
) -> Rect {
    let p = &ctx.palette;
    let badge = (size * 0.32).max(20.);
    let mut editor = rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(if face.is_some() {
            "Change the picture"
        } else {
            "Choose a picture"
        })
        .on_press(move |_| pick())
        .child(face_avatar(p, key, face, size));
    if face.is_none() {
        editor = editor.child(
            rect()
                .position(Position::new_absolute().right(0.).bottom(0.))
                .layer(Layer::Relative(1))
                .width(Size::px(badge))
                .height(Size::px(badge))
                .corner_radius(badge / 2.)
                .center()
                .background(p.accent)
                .border(
                    Border::new()
                        .fill(p.surface)
                        .width(2.)
                        .alignment(BorderAlignment::Outer),
                )
                .child({
                    let (r, g, b) = p.accent_ink;
                    SvgViewer::new(lucide::plus())
                        .stroke(Color::from_rgb(r, g, b))
                        .width(Size::px(badge * 0.62))
                        .height(Size::px(badge * 0.62))
                }),
        );
    }
    if let Some(remove) = remove {
        let (open, set) = asking;
        let ask_now = {
            let set = set.clone();
            move |e: Event<PressEventData>| {
                e.stop_propagation();
                set(true);
            }
        };
        editor = editor
            .child(
                rect()
                    .position(Position::new_absolute().right(-2.).top(-2.))
                    .layer(Layer::Relative(1))
                    .width(Size::px(badge))
                    .height(Size::px(badge))
                    .corner_radius(badge / 2.)
                    .center()
                    .background(tint(p.danger, p.surface, 0.22))
                    .border(
                        Border::new()
                            .fill(p.surface)
                            .width(2.)
                            .alignment(BorderAlignment::Outer),
                    )
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt("Remove the picture")
                    .on_press(ask_now)
                    .child({
                        let (r, g, b) = p.danger;
                        SvgViewer::new(lucide::x())
                            .stroke(Color::from_rgb(r, g, b))
                            .width(Size::px(badge * 0.62))
                            .height(Size::px(badge * 0.62))
                    }),
            )
            .child(confirm_popup(
                ctx,
                open,
                move || set(false),
                ask,
                "",
                "Remove",
                remove,
            ));
    }
    editor
}

/// A name as [`name_editor`] shows one that is not being edited; by itself, a name that cannot be changed from here.
pub(crate) fn name_shown(p: &Palette, name: &str, size: f32) -> Rect {
    rect().child(crate::sliding_line::scroll(
        label()
            .text(name.to_owned())
            .color(p.text)
            .font_size(size)
            .font_weight(FontWeight::BOLD),
    ))
}

/// A name that is edited by pressing it: it becomes a field with a save mark, and Enter saves too. `editing` is whether it is
/// a field now, and how to make it one or not.
pub(crate) fn name_editor(
    ctx: &Ctx,
    text: State<String>,
    editing: (bool, Rc<dyn Fn(bool)>),
    name: &str,
    size: f32,
    save: impl Fn(String) -> Result<String, String> + 'static,
) -> Rect {
    let p = &ctx.palette;
    let (open, set) = editing;
    if !open {
        let name_now = name.to_owned();
        return name_shown(p, name, size)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(format!("{name}, press to rename"))
            .on_press(move |_| {
                let mut text = text;
                text.set(name_now.clone());
                set(true);
            });
    }
    let save = Rc::new(save);
    let commit = {
        let ctx = ctx.clone();
        let save = save.clone();
        move || {
            let result = save(text.peek().clone());
            if result.is_ok() {
                set(false);
            }
            ctx.say(result);
        }
    };
    let input = field::field(field::Profile::TEXT, text).with(|input| {
        input
            .placeholder("Name")
            .auto_focus(true)
            .width(Size::fill())
    });
    rect().width(Size::fill()).child(field::submit(
        input,
        field::Submit {
            on_submit: EventHandler::new(move |()| commit()),
            button: true,
            enabled: true,
            colour: p.accent,
        },
    ))
}

/// A yes-or-no state as what the editors take: its value now, and how to set it.
pub(crate) fn state_switch(state: State<bool>) -> (bool, Rc<dyn Fn(bool)>) {
    (
        *state.read(),
        Rc::new(move |on| {
            let mut state = state;
            state.set(on);
        }),
    )
}

/// A question over the whole window while `open` holds (`close` ends it): `title`, `words` when there are any, and the answer that does it;
/// pressing outside or Cancel leaves everything as it was.
pub(crate) fn confirm_popup(
    ctx: &Ctx,
    open: bool,
    close: impl Fn() + Clone + 'static,
    title: &str,
    words: &str,
    answer: &str,
    on_answer: impl Fn() + 'static,
) -> Rect {
    let p = &ctx.palette;
    let mut layer = rect()
        .layer(Layer::Overlay)
        .position(Position::new_global());
    if !open {
        return layer;
    }
    let answer_now = {
        let close = close.clone();
        move || {
            close();
            on_answer();
        }
    };
    let mut dialog = rect()
        .width(Size::px(320.))
        .padding(20.)
        .spacing(14.)
        .corner_radius(20.)
        .background(p.surface)
        .border(
            Border::new()
                .fill(p.border)
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
        .a11y_role(AccessibilityRole::Dialog)
        .on_press(|e: Event<PressEventData>| e.stop_propagation())
        .child(
            label()
                .text(title.to_owned())
                .color(p.text)
                .font_size(18.)
                .font_weight(FontWeight::BOLD),
        );
    if !words.is_empty() {
        dialog = dialog.child(body(p, words.to_owned()));
    }
    dialog = dialog.child(
        rect()
            .width(Size::fill())
            .horizontal()
            .main_align(Alignment::end())
            .spacing(8.)
            .child(pill_sized(
                p,
                "Cancel",
                Kind::Quiet,
                40.,
                16.,
                close.clone(),
            ))
            .child(pill_sized(p, answer, Kind::Danger, 40., 16., answer_now)),
    );
    let (r, g, b) = p.background;
    layer = layer.child(PopupBackground::new(
        dialog.into(),
        move |_| close(),
        Color::from_argb(150, r / 3, g / 3, b / 3),
    ));
    layer
}

/// Whether the window moves: as the system asks (Android's "Remove animations"), always still, or always moving. Every
/// animation of the window follows it: the pages, the rail, the switches and their slime, the support button.
pub(crate) fn motion_card(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let state = ctx.motion;
    let link = ctx.link.clone();
    let choice = Segments {
        options: Motion::ALL
            .iter()
            .map(|motion| (motion.id().to_owned(), motion.name().to_owned()))
            .collect(),
        chosen: state.read().id().to_owned(),
        enabled: true,
        fill: true,
        ink: None,
        palette: *p,
        reduced_motion: ctx.reduced_motion,
        on_select: EventHandler::new(move |id: String| {
            if let Some(motion) = Motion::from_id(&id) {
                let mut state = state;
                state.set(motion);
                let _ = link.0.set_preference(Motion::PREFERENCE, motion.id());
            }
        }),
    };
    let system = if ctx.system_reduced {
        "The system asks for less motion now."
    } else {
        "The system does not ask for less motion now."
    };
    card(p)
        .child(kicker(p, "Motion"))
        .child(choice)
        .child(body(
            p,
            format!(
                "System follows Android's Remove animations. Reduced keeps the window still: pages, switches and the slime \
                 change at once. {system}"
            ),
        ))
}

/// About, as Peersus has it: what Athena is and keeps, its licence and voluntary support. The risks, the projects it stands
/// on and the notices follow as cards of their own.
pub(crate) fn about_card(ctx: &Ctx) -> Rect {
    about_card_saying(
        ctx,
        "Lets a computer you approve use this phone's ADB over any network, and gives the apps you allow a privileged \
         service through Athena's own API or compatible interfaces.",
        "A key for this phone, the computers and apps you allowed, your choices, and what the apps did. Nothing is sent \
         anywhere else.",
    )
}

/// The About card with what Athena does and keeps on this kind of device.
pub(crate) fn about_card_saying(ctx: &Ctx, does: &str, keeps: &str) -> Rect {
    let p = &ctx.palette;
    let fact = |name: &str, value: String| {
        rect()
            .spacing(2.)
            .child(label().text(name.to_owned()).color(p.muted).font_size(12.))
            .child(label().text(value).color(p.text).font_size(14.))
    };
    let mut about = card(p).child(kicker(p, "About"));
    for (name, value) in [
        ("Athena", env!("CARGO_PKG_VERSION").to_owned()),
        ("Licence", about::APPLICATION_LICENCE.to_owned()),
        ("What it does", does.to_owned()),
        ("What it keeps", keeps.to_owned()),
    ] {
        about = about.child(fact(name, value));
    }
    about = about.child(Support {
        palette: *p,
        link: ctx.link.clone(),
        reduced: ctx.reduced_motion,
    });
    about
}

pub(crate) fn risks_card(p: &Palette) -> Rect {
    let mut risks = card(p).child(kicker(p, "Important: risks"));
    for paragraph in about::DISCLAIMER {
        risks = risks.child(body(p, *paragraph).font_size(13.));
    }
    risks
}

pub(crate) fn credits_card(p: &Palette) -> Rect {
    let mut credits = card(p).child(kicker(p, "Built with"));
    for section in about::SECTIONS {
        credits = credits.child(kicker(p, section.title));
        for credit in section.credits {
            credits = credits.child(
                rect()
                    .width(Size::fill())
                    .spacing(2.)
                    .child(
                        label()
                            .text(format!("{} · {}", credit.name, credit.licence))
                            .color(p.text)
                            .font_size(14.)
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(body(p, credit.purpose).font_size(13.))
                    .child(mono(credit.url.to_owned(), p.muted, 11.)),
            );
        }
    }
    credits
}

pub(crate) fn notices_card(p: &Palette) -> Rect {
    card(p)
        .child(kicker(p, "Athena · Notice"))
        .child(
            label()
                .text(about::paragraphs(about::PROJECT_NOTICE))
                .color(p.muted)
                .font_size(12.),
        )
        .child(kicker(p, "Licences"))
        .child(NoticeList(*p))
}

#[derive(PartialEq)]
struct NoticeList(Palette);

impl Component for NoticeList {
    fn render(&self) -> impl IntoElement {
        let p = &self.0;
        let opened = use_state(|| None::<usize>);
        let mut list = rect().width(Size::fill());
        let documents = [("Third-party notices", None)];
        let licences = about::LICENCES
            .iter()
            .map(|&(name, text)| (name, Some(text)));
        for (index, (name, text)) in documents.into_iter().chain(licences).enumerate() {
            let visible = *opened.read() == Some(index);
            let sign = if visible { "−" } else { "+" };
            list = list.child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(44.))
                    .horizontal()
                    .cross_align(Alignment::center())
                    .content(Content::flex())
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(name.to_owned())
                    .on_press(move |_| {
                        let mut opened = opened;
                        opened.set((!visible).then_some(index));
                    })
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .child(label().text(name).color(p.text).font_size(14.)),
                    )
                    .child(label().text(sign).color(p.muted).font_size(17.)),
            );
            if visible {
                let words = text
                    .map(about::paragraphs)
                    .unwrap_or_else(|| about::NOTICES.join("\n\n"));
                list = list.child(body(p, words).font_size(13.));
            }
        }
        list
    }
}
/// The ways to start the privileged process when it does not run, as Shizuku and Stellar offer them: over this phone's own
/// wireless debugging (pair once, then Start), with root, or from a computer. What the last start said is shown under them.
fn start_methods(ctx: &Ctx, card: Rect) -> Rect {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let method = |title: &str, help: &str| {
        rect()
            .spacing(2.)
            .child(
                label()
                    .text(title.to_owned())
                    .color(p.text)
                    .font_size(15.)
                    .font_weight(FontWeight::BOLD),
            )
            .child(body(p, help.to_owned()).font_size(13.))
    };
    let mut card = card
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(10.)
                .child(dot(p.muted))
                .child(
                    label()
                        .text("Not running")
                        .color(p.text)
                        .font_size(18.)
                        .font_weight(FontWeight::BOLD),
                ),
        )
        .child(body(
            p,
            "Start Athena to let approved apps use its privileged service.",
        ));

    // Wireless debugging.
    let paired = backend.adb_paired();
    let mut buttons = rect().horizontal().spacing(10.);
    if paired {
        let ctx2 = ctx.clone();
        buttons = buttons.child(pill(p, "Start", Kind::Primary, move || {
            after(&ctx2, ctx2.link.0.start_service(StartMethod::Wireless));
        }));
    }
    let ctx2 = ctx.clone();
    buttons = buttons.child(pill(
        p,
        if paired { "Pair again" } else { "Pair" },
        if paired { Kind::Quiet } else { Kind::Primary },
        move || after(&ctx2, ctx2.link.0.begin_pairing()),
    ));
    card = card.child(method(
        "Wireless debugging",
        if paired {
            "Paired with this phone. Connect to Wi-Fi, turn on Wireless debugging in Developer options, then tap Start."
        } else {
            "Once: Pair opens Wireless debugging. Tap Pair device with pairing code there, then type the code in Athena's notification."
        },
    ))
    .child(buttons);

    // Root.
    if backend.root_available() {
        let ctx2 = ctx.clone();
        card = card
            .child(method(
                "Root",
                "Starts it with su; the root manager asks you first.",
            ))
            .child(pill(p, "Start with root", Kind::Quiet, move || {
                after(&ctx2, ctx2.link.0.start_service(StartMethod::Root));
            }));
    }

    // A computer.
    let command = backend.service_command();
    card = card
        .child(method(
            "From a computer",
            "With the phone connected over ADB, run:",
        ))
        .child(mono(command.clone(), p.text, 12.))
        .child(copy_button(ctx, "Copy command", command, "Command copied."));

    if let Some(progress) = backend.start_progress() {
        card = card.child(
            rect()
                .padding(12.)
                .corner_radius(12.)
                .background(p.raised)
                .child(body(p, progress).font_size(13.)),
        );
    }
    card
}

/// The process that gives apps their privileged API: whether it runs, whose rights it has, which apps are attached, and how to
/// start it when it does not run.
/// Another Shizuku or Stellar service beside Athena's: apps keep the first Binder that reaches them, so some never see Athena.
/// Said plainly, with the way to stop it; an installed manager whose service is off is a quiet reminder.
fn rivals_block(ctx: &Ctx) -> Option<Rect> {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let rivals = backend.rivals();
    if rivals.is_empty() {
        let installed = backend.installed_managers();
        if installed.is_empty() {
            return None;
        }
        return Some(
            rect().width(Size::fill()).child(
                body(
                    p,
                    format!(
                        "{} is installed. Keep its service off while Athena runs, or apps may get it instead of Athena.",
                        installed.join(" and ")
                    ),
                )
                .font_size(13.),
            ),
        );
    }
    // One per owner app, however many of its processes run.
    let mut owners: Vec<(String, String)> = Vec::new();
    for rival in &rivals {
        if !owners.iter().any(|(_, package)| *package == rival.package) {
            owners.push((rival.name.clone(), rival.package.clone()));
        }
    }
    let who = owners
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(" and ");
    let stop = {
        let ctx = ctx.clone();
        pill_sized(p, "Stop it", Kind::Danger, 40., 16., move || {
            ctx.say(
                ctx.link
                    .0
                    .stop_rivals()
                    .map(|count| format!("Stopped {count} other service(s).")),
            );
        })
    };
    let mut buttons = rect().horizontal().spacing(10.).child(stop);
    for (name, package) in owners {
        let ctx = ctx.clone();
        let label_text = format!("Open {name}");
        buttons = buttons.child(pill_sized(
            p,
            &label_text,
            Kind::Quiet,
            40.,
            16.,
            move || {
                after(&ctx, ctx.link.0.open_manager(&package));
            },
        ));
    }
    Some(
        rect()
            .width(Size::fill())
            .padding(12.)
            .spacing(8.)
            .corner_radius(14.)
            .background(tint(p.attention, p.surface, 0.14))
            .child(
                label()
                    .text(format!("{who}'s service is running too"))
                    .color(p.attention)
                    .font_size(15.)
                    .font_weight(FontWeight::BOLD),
            )
            .child(body(
                p,
                "Apps take whichever service reaches them first, so some will not see Athena. Stop it while Athena runs; \
                 you can start it again later.",
            ).font_size(13.))
            .child(buttons),
    )
}

pub(crate) fn service_card(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let mut card = card(p).spacing(14.).child(kicker(p, "Privileged service"));
    if backend.service_starting() {
        let progress = backend
            .start_progress()
            .unwrap_or_else(|| "Starting the privileged service…".to_owned());
        return card.child(body(p, progress));
    }
    if let Some(block) = rivals_block(ctx) {
        card = card.child(block);
    }
    let Some(info) = backend.service() else {
        return start_methods(ctx, card);
    };
    card = card
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::center())
                .spacing(10.)
                .child(dot(p.accent))
                .child(
                    label()
                        .text(format!("Running as {}", info.runs_as))
                        .color(p.text)
                        .font_size(18.)
                        .font_weight(FontWeight::BOLD),
                ),
        )
        .child(body(
            p,
            format!(
                "Available APIs: {}. Apps still need approval under Access.",
                info.apis.join(", ")
            ),
        ));
    if info.clients.is_empty() {
        card = card.child(body(p, "No app is attached yet."));
    } else {
        card = card.child(kicker(p, "Attached apps"));
        for client in &info.clients {
            card = card.child(
                rect()
                    .horizontal()
                    .cross_align(Alignment::center())
                    .content(Content::flex())
                    .spacing(10.)
                    .child(rect().width(Size::flex(1.)).child(mono(
                        client.package.clone(),
                        p.text,
                        12.,
                    )))
                    .child(chip(p, &client.api, p.accent)),
            );
        }
    }
    if let Some(progress) = backend.start_progress() {
        card = card.child(body(p, progress).font_size(13.));
    }
    let restarter = ctx.clone();
    let stopper = ctx.clone();
    card.child(
        rect()
            .horizontal()
            .spacing(10.)
            .child(pill(p, "Restart", Kind::Primary, move || {
                after(
                    &restarter,
                    restarter.link.0.start_service(StartMethod::Restart),
                );
            }))
            .child(pill(p, "Stop", Kind::Quiet, move || {
                stopper.say(
                    stopper
                        .link
                        .0
                        .stop_service()
                        .map(|()| "The privileged service is stopping.".to_owned()),
                );
            })),
    )
}
/// Shared layout for stored flags and switches that open a confirmation or system page.
pub(crate) fn switch_row(
    p: &Palette,
    title: &'static str,
    help: &'static str,
    on: bool,
    change: impl Fn(bool) + 'static,
) -> Rect {
    let handler = EventHandler::new(change);
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(12.)
        .child(
            rect()
                .width(Size::flex(1.))
                .spacing(2.)
                .child(
                    label()
                        .text(title)
                        .color(p.text)
                        .font_size(15.)
                        .font_weight(FontWeight::BOLD),
                )
                .child(body(p, help).font_size(13.)),
        )
        .child(Switch::new(WritableSetter::new(on, handler)))
}

/// What the system does to Athena without its window, as `words` in `ink`, and the way to the system's page where the
/// person chooses, under `pill`.
fn system_row(
    ctx: &Ctx,
    words: String,
    ink: Rgb,
    pill: &'static str,
    open: fn(&Ctx) -> Result<(), String>,
) -> Rect {
    let p = &ctx.palette;
    let action = ctx.clone();
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(12.)
        .child(
            rect()
                .width(Size::flex(1.))
                .child(label().text(words).color(ink).font_size(13.)),
        )
        .child(pill_sized(p, pill, Kind::Quiet, 40., 16., move || {
            after(&action, open(&action));
        }))
}

/// How the system treats Athena without its window, and the way to Athena's page in the system's settings. The system
/// decides this, not Athena: it is read again whenever the window comes back.
fn battery_row(ctx: &Ctx, battery: BatteryUse, ink: Rgb) -> Rect {
    system_row(ctx, battery.words().to_owned(), ink, "Battery", |ctx| {
        ctx.link.0.open_battery_settings()
    })
}

/// That the phone stopped Athena behind its back and for how long, and the way to the system's battery page, where its
/// maker's battery manager is. Shown whatever [`battery_row`] says: Android's choice did not prevent it.
fn held_row(ctx: &Ctx, longest: std::time::Duration, ink: Rgb) -> Rect {
    system_row(ctx, held_words(longest), ink, "Manager", |ctx| {
        ctx.link.0.open_battery_manager()
    })
}

/// Keep the network as `next` and say so when the host had to be started again for it. Whether it was kept.
fn set_network(ctx: &Ctx, next: &NetworkChoices) -> bool {
    match ctx.link.0.set_network(next) {
        Ok(true) => {
            ctx.say(Ok(
                "The host started again on the network you chose. Paired devices come back by themselves."
                    .to_owned(),
            ));
            true
        }
        Ok(false) => {
            ctx.bump();
            true
        }
        Err(words) => {
            ctx.say(Err(words));
            false
        }
    }
}

/// What a reach means, in the words under its switch.
fn reach_words(reach: &str) -> &'static str {
    match reach {
        NetworkChoices::LAN => {
            "Only devices on a network this one is on reach it. No relay and no lookup are used, and nothing about this \
             device leaves that network."
        }
        NetworkChoices::RELAY => {
            "Directly whenever the two devices find a path, and through your relay, and no other, when they do not. It \
             learns which keys talk and from which addresses, never what they say. Finding a device by its key alone \
             still asks the public lookup."
        }
        _ => {
            "Directly whenever the two devices find a path, and through a public relay when they do not. A relay learns \
             which keys talk and from which addresses, never what they say."
        }
    }
}

/// The three reaches as one switch. A relay of one's own that is not named yet only opens its field: nothing changes
/// until it is named.
fn reach_row(ctx: &Ctx, now: &NetworkChoices, shown: &str) -> Segments {
    let action = ctx.clone();
    let now = now.clone();
    Segments {
        options: [
            (NetworkChoices::LAN, "Local"),
            (NetworkChoices::PUBLIC, "Public"),
            (NetworkChoices::RELAY, "My relay"),
        ]
        .into_iter()
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .collect(),
        chosen: shown.to_owned(),
        enabled: true,
        fill: true,
        ink: None,
        palette: ctx.palette,
        reduced_motion: ctx.reduced_motion,
        on_select: EventHandler::new(move |chosen: String| {
            let mut naming = action.naming_relay;
            if chosen == NetworkChoices::RELAY && now.relay.is_empty() {
                naming.set(true);
                return;
            }
            naming.set(false);
            if chosen != now.reach {
                set_network(
                    &action,
                    &NetworkChoices {
                        reach: chosen,
                        ..now.clone()
                    },
                );
            }
        }),
    }
}

/// The relay's address, kept when it is submitted.
fn relay_field(ctx: &Ctx, now: &NetworkChoices) -> Rect {
    let p = &ctx.palette;
    let text = ctx.relay_url;
    let action = ctx.clone();
    let now = now.clone();
    let input = field::field(field::Profile::ADDRESS, text).with(|input| {
        input
            .placeholder("https://relay.example.org")
            .width(Size::fill())
    });
    rect().width(Size::fill()).child(field::submit(
        input,
        field::Submit {
            on_submit: EventHandler::new(move |()| {
                let next = NetworkChoices {
                    reach: NetworkChoices::RELAY.to_owned(),
                    relay: text.peek().trim().to_owned(),
                    ..now.clone()
                };
                if set_network(&action, &next) {
                    let mut naming = action.naming_relay;
                    naming.set(false);
                }
            }),
            button: true,
            enabled: true,
            colour: p.accent,
        },
    ))
}

/// Where the endpoint listens: every address this device has, or one of them alone.
fn listen_row(ctx: &Ctx, now: &NetworkChoices) -> Rect {
    let p = &ctx.palette;
    // Every address first; then the ones this device has now, and the one chosen when the device no longer has it.
    let mut addresses = vec![String::new()];
    addresses.extend(now.addresses.iter().cloned());
    if !addresses.contains(&now.listen) {
        addresses.push(now.listen.clone());
    }
    let mut row = rect()
        .width(Size::fill())
        .horizontal()
        .spacing(8.)
        .content(Content::wrap_spacing(8.));
    for address in addresses {
        let chosen = address == now.listen;
        let words = if address.is_empty() {
            "Every address".to_owned()
        } else {
            address.clone()
        };
        let action = ctx.clone();
        let next = NetworkChoices {
            listen: address,
            ..now.clone()
        };
        row = row.child(pill_sized(
            p,
            &words,
            if chosen { Kind::Primary } else { Kind::Quiet },
            40.,
            16.,
            move || {
                if !chosen {
                    set_network(&action, &next);
                }
            },
        ));
    }
    rect()
        .width(Size::fill())
        .spacing(8.)
        .child(
            label()
                .text("Listens on")
                .color(p.text)
                .font_size(15.)
                .font_weight(FontWeight::BOLD),
        )
        .child(row)
        .child(
            body(
                p,
                "One address alone leaves the others silent. If this device loses that address, the host stays off \
                 rather than listen elsewhere, until you choose again.",
            )
            .font_size(13.),
        )
}

/// How this device stands on the network, as its person chooses: how far it reaches and through whose relay, on which of
/// its addresses it listens, and whether it is found there. Three separate choices: being found changes nothing about who
/// can connect, and neither changes who is allowed. `None` where the backend has none of them.
pub(crate) fn network_card(ctx: &Ctx) -> Option<Rect> {
    let p = &ctx.palette;
    let now = ctx.link.0.network()?;
    let shown = if *ctx.naming_relay.read() {
        NetworkChoices::RELAY
    } else {
        now.reach.as_str()
    };
    let mut card = card(p)
        .spacing(14.)
        .child(kicker(p, "Network"))
        .child(reach_row(ctx, &now, shown))
        .child(body(p, reach_words(shown)).font_size(13.));
    match shown {
        NetworkChoices::RELAY => card = card.child(relay_field(ctx, &now)),
        NetworkChoices::LAN => card = card.child(listen_row(ctx, &now)),
        _ => {}
    }
    let action = ctx.clone();
    let choices = now.clone();
    Some(
        card.child(switch_row(
            p,
            "Discoverable on this network",
            "While the host is on it announces itself, so that devices on this network find it without a connect code. \
             Off, it is reached as before by its connect code and by the devices already paired; it is only not shown.",
            now.discoverable,
            move |on| {
                set_network(
                    &action,
                    &NetworkChoices {
                        discoverable: on,
                        ..choices.clone()
                    },
                );
            },
        ))
        .child(
            body(
                p,
                "Another reach or address starts the host again: open sessions end, and paired devices come back by \
                 themselves.",
            )
            .font_size(13.),
        ),
    )
}

/// How the phone behaves when the window is not there, and the host's emergency switch.
pub(crate) fn background_card(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let mut card = card(p).spacing(16.).child(kicker(p, "Background"));
    for flag in Flag::ALL {
        let action = ctx.clone();
        card = card.child(switch_row(
            p,
            flag.title(),
            flag.help(),
            ctx.link.0.flag(flag),
            move |value| after(&action, action.link.0.set_flag(flag, value)),
        ));
    }
    // Beside the choice it decides: keeping the host running is Athena's word, and the system's is this one.
    if let Some(battery) = ctx.link.0.battery_use() {
        let mut block = rect()
            .width(Size::fill())
            .spacing(2.)
            .child(
                label()
                    .text("Battery use")
                    .color(p.text)
                    .font_size(15.)
                    .font_weight(FontWeight::BOLD),
            )
            .child(battery_row(ctx, battery, p.muted));
        if let Some(longest) = ctx.link.0.held_still() {
            block = block.child(held_row(ctx, longest, p.attention));
        }
        card = card.child(block);
    }
    if let Some(on) = ctx.link.0.wireless_restore() {
        let action = ctx.clone();
        card = card.child(switch_row(
            p,
            "Automatically restore Wireless debugging",
            "Keep Wireless debugging on while Wi-Fi, the background host and the privileged service are active. \
             Turn this off before disabling debugging in Android settings.",
            on,
            move |_| after(&action, action.link.0.configure_wireless_restore()),
        ));
    }
    if let Some(on) = ctx.link.0.overlay_allowed() {
        let action = ctx.clone();
        card = card.child(switch_row(
            p,
            "Ask over other apps",
            "When an app asks for the privileged service, its question is a card in the middle of the screen, \
             whatever is open. Without it the question is a notification.",
            on,
            move |_| after(&action, action.link.0.open_overlay_settings()),
        ));
    }
    card.child(emergency_row(ctx))
}

/// The host's emergency switch on a phone: it is on whenever Athena runs, and this turns it off at once, for good, until it
/// is turned on again.
fn emergency_row(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let on = ctx.link.0.host_on();
    rect()
        .width(Size::fill())
        .spacing(10.)
        .child(
            label()
                .text("Emergency off")
                .color(p.text)
                .font_size(15.)
                .font_weight(FontWeight::BOLD),
        )
        .child(
            body(
                p,
                if on {
                    "The host is on whenever Athena runs. Turning it off cuts every paired device off at once, and it \
                     stays off, also after a restart, until you turn it on."
                } else {
                    "The host is off: nothing can reach this phone until you turn it on."
                },
            )
            .font_size(13.),
        )
        .child(host_switch(ctx, on))
}

/// Turn the host off on purpose, or on again; the choice is kept.
fn host_switch(ctx: &Ctx, on: bool) -> Rect {
    let ctx = ctx.clone();
    pill(
        &ctx.palette.clone(),
        if on { "Turn off now" } else { "Turn on" },
        if on { Kind::Danger } else { Kind::Primary },
        move || {
            let backend = ctx.link.0.clone();
            let turning_on = !backend.host_on();
            ctx.say(backend.set_host(turning_on).map(|()| {
                if turning_on {
                    "Host is on.".to_owned()
                } else {
                    "Host is off. It stays off until you turn it on.".to_owned()
                }
            }));
        },
    )
}

/// How the window looks: the page (the system's own, or one of eleven) as a small picture each, and the accent colour.
pub(crate) fn appearance_card(ctx: &Ctx) -> Rect {
    let p = &ctx.palette;
    let backend = ctx.link.0.clone();
    let chosen = backend.appearance();
    let accent_now = backend.accent();
    let mut grid = rect().width(Size::fill()).spacing(14.);
    for row in Appearance::ALL.chunks(3) {
        let mut line = rect()
            .horizontal()
            .width(Size::fill())
            .spacing(10.)
            .content(Content::flex());
        for &choice in row {
            line = line.child(rect().width(Size::flex(1.)).child(AppearanceTile {
                choice,
                selected: choice == chosen,
                accent: accent_now,
                palette: *p,
                on_press: {
                    let ctx = ctx.clone();
                    EventHandler::new(move |choice: Appearance| {
                        after(&ctx, ctx.link.0.set_appearance(choice));
                    })
                },
            }));
        }
        grid = grid.child(line);
    }
    let mut swatches = rect().horizontal().spacing(10.);
    for accent in Accent::ALL {
        let tone = accent.tone(ctx.dark);
        let selected = accent == accent_now;
        let ctx = ctx.clone();
        let mut swatch = rect()
            .width(Size::px(34.))
            .height(Size::px(34.))
            .center()
            .corner_radius(17.)
            .background(tone)
            .border(
                Border::new()
                    .fill(if selected { p.text } else { p.border })
                    .width(if selected { 2. } else { 1. })
                    .alignment(BorderAlignment::Outer),
            )
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(accent.name())
            .on_press(move |_| after(&ctx, ctx.link.0.set_accent(accent)));
        if selected {
            let (r, g, b) = on_accent(tone);
            swatch = swatch.child(
                SvgViewer::new(lucide::check())
                    .stroke(Color::from_rgb(r, g, b))
                    .width(Size::px(18.))
                    .height(Size::px(18.)),
            );
        }
        swatches = swatches.child(swatch);
    }
    // Where the Access switch's slime rests, for the hand that reaches it.
    let side_state = ctx.slime_side;
    let link = ctx.link.clone();
    let side = Segments {
        options: Side::ALL
            .iter()
            .map(|side| (side.id().to_owned(), side.name().to_owned()))
            .collect(),
        chosen: side_state.read().id().to_owned(),
        enabled: true,
        fill: true,
        ink: None,
        palette: *p,
        reduced_motion: ctx.reduced_motion,
        on_select: EventHandler::new(move |id: String| {
            if let Some(side) = Side::from_id(&id) {
                let mut state = side_state;
                state.set(side);
                let _ = link.0.set_preference(Side::PREFERENCE, side.id());
            }
        }),
    };
    use crate::terminal_font::TerminalFont;
    let font = ctx.terminal_font.read().clone();
    let custom = ctx.custom_font.read().clone();
    let name = |f: &TerminalFont| {
        f.display_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(f.name)
            .to_owned()
    };
    let fonts = Select::new()
        .theme(SelectThemePartial::default().width(Size::fill()))
        .list_match_width(true)
        .selected_item(
            rect()
                .width(Size::flex(1.))
                .child(font.line(name(&font), p.text, 15.).max_lines(1)),
        )
        .children(
            TerminalFont::ALL
                .into_iter()
                .chain(custom.clone())
                .map(|mut choice| {
                    let ctx = ctx.clone();
                    choice.ligatures = font.ligatures;
                    let selected = choice.id == font.id;
                    let preview = rect()
                        .spacing(3.)
                        .child(
                            choice
                                .line(name(&choice), if selected { p.accent } else { p.text }, 15.)
                                .max_lines(1),
                        )
                        .child(
                            choice
                                .line("Aa 0O 1lI  =>  !=  ->  {}", p.muted, 13.)
                                .max_lines(1),
                        );
                    MenuItem::new()
                        .selected(selected)
                        .child(preview)
                        .on_press(move |_| {
                            match ctx
                                .link
                                .0
                                .set_preference(TerminalFont::PREFERENCE, choice.id)
                            {
                                Ok(()) => {
                                    let mut current = ctx.terminal_font;
                                    current.set(choice.clone());
                                }
                                Err(error) => ctx.say(Err(error)),
                            }
                        })
                }),
        );
    card(p)
        .child(kicker(p, "Appearance"))
        .child(grid)
        .child(kicker(p, "Accent"))
        .child(swatches)
        .child(crate::accent_picker::AccentPicker {
            selected: accent_now,
            palette: *p,
            dark: ctx.dark,
            apply: {
                let ctx = ctx.clone();
                EventHandler::new(move |accent| after(&ctx, ctx.link.0.set_accent(accent)))
            },
        })
        .child(kicker(p, "Switch slime rests on"))
        .child(side)
        .child(kicker(p, "Terminal font"))
        .child(fonts)
        .maybe_child(ctx.link.0.fonts().map(|_| {
            let ctx = ctx.clone();
            let action = if custom.is_some() {
                "Replace font…"
            } else {
                "Add font…"
            };
            rect()
                .width(Size::fill())
                .spacing(6.)
                .child(pill(p, action, Kind::Quiet, move || {
                    crate::terminal_font::choose(&ctx)
                }))
                .child(
                    body(
                        p,
                        custom
                            .as_ref()
                            .and_then(|f| f.display_name.as_deref())
                            .unwrap_or("TrueType or OpenType · up to 16 MiB"),
                    )
                    .font_size(13.),
                )
        }))
        .child(switch_row(
            p,
            "Ligatures",
            "Join operators like => and != without changing the text.",
            font.ligatures,
            {
                let ctx = ctx.clone();
                move |enabled| {
                    let setting = if enabled { "on" } else { "off" };
                    match ctx.link.0.set_preference(TerminalFont::LIGATURES, setting) {
                        Ok(()) => {
                            let mut current = ctx.terminal_font;
                            current.write().ligatures = enabled;
                        }
                        Err(error) => ctx.say(Err(error)),
                    }
                }
            },
        ))
        .child(font.line("~/src  =>  !=  ->  日本語  한글  中文  🌍", p.text, 13.))
}

/// What a window would look like in `page`: a ground, a card on it, and the accent and muted words, in a small picture; `half`
/// when it shares the picture with another and has room for the accent only.
fn appearance_preview(page: Palette, half: bool) -> Rect {
    let pill = |ink: Rgb, width: f32| {
        rect()
            .width(Size::px(width))
            .height(Size::px(6.))
            .corner_radius(3.)
            .background(ink)
    };
    rect()
        .width(Size::flex(1.))
        .height(Size::px(52.))
        .padding(8.)
        .spacing(6.)
        .background(page.background)
        .child(
            rect()
                .width(Size::fill())
                .height(Size::px(16.))
                .corner_radius(6.)
                .background(page.surface)
                .border(
                    Border::new()
                        .fill(page.border)
                        .width(1.)
                        .alignment(BorderAlignment::Inner),
                ),
        )
        .child({
            let mut words = rect()
                .horizontal()
                .spacing(4.)
                .child(pill(page.accent, 22.));
            if !half {
                words = words.child(pill(page.muted, 30.));
            }
            words
        })
}

/// One choice of look, drawn as the page it gives (the system's own as light beside black), with its name under it. Focusable
/// and pressed like the toolkit's button (a pointer, or Enter or Space while it holds the keyboard's focus), with a ring while
/// the keyboard is on it.
#[derive(PartialEq)]
struct AppearanceTile {
    choice: Appearance,
    selected: bool,
    accent: Accent,
    palette: Palette,
    on_press: EventHandler<Appearance>,
}

impl Component for AppearanceTile {
    fn render(&self) -> impl IntoElement {
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let ringed = focus() == Focus::Keyboard;
        let p = &self.palette;
        let marked = self.selected || ringed;
        let mut picture = rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::flex())
            .corner_radius(12.)
            .overflow(Overflow::Clip)
            .border(
                Border::new()
                    .fill(if marked { p.text } else { p.border })
                    .width(if marked { 2. } else { 1. })
                    .alignment(BorderAlignment::Outer),
            );
        picture = match self.choice.page() {
            Some((page, dark)) => picture.child(appearance_preview(
                with_accent(page, dark, self.accent),
                false,
            )),
            None => picture
                .child(appearance_preview(
                    with_accent(LIGHT, false, self.accent),
                    true,
                ))
                .child(appearance_preview(
                    with_accent(BLACK, true, self.accent),
                    true,
                )),
        };
        let (choice, press) = (self.choice, self.on_press.clone());
        rect()
            .width(Size::fill())
            .spacing(8.)
            .a11y_id(a11y_id)
            .a11y_role(AccessibilityRole::RadioButton)
            .a11y_alt(self.choice.name())
            .a11y_focusable(true)
            .on_press(move |_| {
                a11y_id.request_focus();
                press.call(choice);
            })
            .child(picture)
            .child(
                label()
                    .width(Size::fill())
                    .text(self.choice.name())
                    .text_align(TextAlign::Center)
                    .color(if self.selected { p.text } else { p.muted })
                    .font_size(12.)
                    .font_weight(if self.selected {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    }),
            )
    }
}

/// Say what went wrong, or draw again with what was just chosen.
fn after(ctx: &Ctx, result: Result<(), String>) {
    match result {
        Ok(()) => ctx.bump(),
        Err(words) => ctx.say(Err(words)),
    }
}

#[test]
fn activity_slime_animates_in_both_directions_across_the_terminal() {
    use freya_testing::prelude::*;
    use std::time::Duration;

    for reduced_motion in [false, true] {
        let mut runner = launch_test(move || {
            let mut tab = use_state(|| "Diagnostics".to_owned());
            let chosen = tab.read().clone();
            let line = (chosen == "Terminal").then(|| label().text("Command").into());
            let switch = Segments {
                options: ["Activity", "Diagnostics", "Terminal"]
                    .map(|name| (name.to_owned(), name.to_owned()))
                    .into(),
                chosen,
                enabled: true,
                fill: true,
                ink: None,
                palette: BLACK,
                reduced_motion,
                on_select: EventHandler::new(move |id| tab.set(id)),
            };
            activity_controls(switch, line)
        });
        let tick = Duration::from_millis(5);
        runner.poll_n(tick, 4);
        for to in ["Terminal", "Diagnostics"] {
            runner.animation_clock().enable();
            let point = runner.query(&find::text(to)).get().center();
            runner.press_touch_at(point);
            runner.release_touch_at(point);
            runner.poll_n(tick, 4);
            assert_eq!(
                runner.query(&find::text("Command")).count(),
                usize::from(to == "Terminal")
            );

            // After the line has changed, only reduced motion should already show the final frame.
            let first = runner.render();
            runner.animation_clock().disable();
            runner.poll_n(tick, 5);
            let settled = runner.render();
            assert_eq!(
                first.as_bytes() == settled.as_bytes(),
                reduced_motion,
                "switching to {to}"
            );
        }
    }
}
