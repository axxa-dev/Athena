//! A menu over the page: what a `•••` button or a dropdown of the settings opens. The page below keeps its place, takes no
//! input meanwhile, and is given back by a choice, a press outside or Back.
use super::*;
use xen::Label;

const ROW: f32 = 42.;
const NOTE: f32 = 19.;
const PAD: f32 = 6.;
/// Between the menu and what opened it, and between it and the edges of the page.
const GAP: f32 = 4.;
/// The scroll target of its choices, the same as the device picker's: one of the two is open at a time.
const LIST: u64 = 2;

struct Item {
    title: String,
    action: Action,
    selected: bool,
    ink: u32,
}

/// Gathered while the page is painted, and painted after it (see [`Ui::menu_over`]).
pub(super) struct Menu {
    anchor: Rect,
    width: f32,
    /// Said above the choices, one line each.
    notes: Vec<String>,
    items: Vec<Item>,
}

impl App {
    /// Whether a menu of this kind is open. The device picker and the fonts have lists of their own, and the notifications
    /// unfold in the page: they are read, not chosen from.
    pub fn menu_open(&self) -> bool {
        self.expanded
            .as_deref()
            .is_some_and(|key| !matches!(key, "targets" | "fonts" | "notices"))
    }
}

impl Ui<'_> {
    /// Open the menu `anchor` belongs to, with nothing in it yet.
    pub fn open_menu(&mut self, anchor: Rect, width: f32) {
        if self.s.visible(anchor).h > 0. {
            self.menu = Some(Menu {
                anchor,
                width,
                notes: Vec::new(),
                items: Vec::new(),
            });
        }
    }

    pub fn menu_note<'t>(&mut self, text: impl Into<Text<'t>>) {
        let said = self.written(&text.into()).into_owned();
        if let Some(menu) = &mut self.menu {
            menu.notes.push(said);
        }
    }

    pub fn option<'t>(&mut self, title: impl Into<Text<'t>>, action: Action, selected: bool) {
        let ink = if selected { self.p.gold } else { self.p.ink };
        self.menu_item(title.into(), action, selected, ink);
    }

    /// A choice that takes something away.
    pub fn danger<'t>(&mut self, title: impl Into<Text<'t>>, action: Action) {
        self.menu_item(title.into(), action, false, self.p.danger);
    }

    fn menu_item(&mut self, title: Text<'_>, action: Action, selected: bool, ink: u32) {
        let said = self.written(&title).into_owned();
        if let Some(menu) = &mut self.menu {
            menu.items.push(Item {
                title: said,
                action,
                selected,
                ink,
            });
        }
    }

    /// Paint `menu` over the page in `body`: under what opened it, or above where there is more room.
    pub fn menu_over(&mut self, menu: &Menu, body: Rect, window: Rect) {
        let (app, p) = (self.app, self.p);
        let Some(key) = &app.expanded else { return };
        let close = self.ids.bind(Action::Expand(key.clone()));
        self.s.modal(|s| {
            s.on_key(Key::Back, close);
            s.hit(window, close);
        });
        let notes = if menu.notes.is_empty() {
            0.
        } else {
            menu.notes.len() as f32 * NOTE + 2. * PAD
        };
        let anchor = menu.anchor;
        let above = anchor.y - body.y - 2. * GAP;
        let below = body.y + body.h - anchor.y - anchor.h - 2. * GAP;
        let wanted = notes + menu.items.len() as f32 * ROW + 2. * PAD;
        let down = below >= wanted || below >= above;
        let h = wanted.min(if down { below } else { above });
        let w = menu.width.min(body.w - 2. * GAP);
        let shift = (1.
            - app
                .expanded_at
                .map_or(1., |start| self.s.entrance(start, app.duration(160))))
            * GAP;
        let popup = Rect::new(
            (anchor.x + anchor.w - w).max(body.x + GAP),
            if down {
                anchor.y + anchor.h + GAP - shift
            } else {
                anchor.y - GAP - h + shift
            },
            w,
            h,
        );
        self.panel(popup);
        // A press between two choices is not one outside.
        self.s.hit(popup, 0);
        for (n, note) in menu.notes.iter().enumerate() {
            Label::new(note, 12., p.muted).shrink_to_fit(9.).paint(
                self.s,
                popup.at(
                    PAD + 10.,
                    2. * PAD + n as f32 * NOTE,
                    w - 2. * PAD - 20.,
                    NOTE,
                ),
            );
        }
        if notes > 0. {
            self.s
                .quad(popup.at(1., notes + PAD - 1., w - 2., 1.), 0., p.line);
        }
        let rows = popup.at(
            PAD,
            notes + PAD,
            w - 2. * PAD,
            (h - notes - 2. * PAD).max(0.),
        );
        let ids = &mut *self.ids;
        app.menu_list.borrow_mut().paint(
            self.s,
            rows,
            menu.items.len(),
            ROW,
            LIST,
            |s, index, row| {
                let item = &menu.items[index];
                let mut u = Ui::new(s, ids, app);
                u.surface(
                    row.inset(0., 1.),
                    item.action.clone(),
                    if item.selected { p.selected } else { p.card },
                );
                Label::new(&item.title, 14., item.ink)
                    .shrink_to_fit(10.)
                    .paint(u.s, row.at(12., 0., row.w - 50., row.h));
                if item.selected {
                    u.icon(row.at(row.w - 34., 1., 28., 40.), "", p.gold);
                }
            },
        );
    }
}
