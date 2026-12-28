//! Looking for something among the settings. What is found stands there as it does on its page, so it is changed where it
//! is found; and nothing is told twice: a part of a page is known by the words it says when it is drawn, so there is no
//! list of what there is that could fall behind.
use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// A part of a page, drawn where the one before it ended.
type Part = fn(&mut Ui<'_>);

/// What each part said, by the part, until something changes (see [`mobile::ViewData`]).
pub(super) type Heard = RefCell<HashMap<usize, Rc<str>>>;

/// The settings of a page: its first column, and its second.
type Columns = [&'static [Part]; 2];

/// What this computer lets others do, and how it is kept.
const COMPUTER: Columns = [
    &[
        // Somebody waits for an answer.
        |u| u.requests(),
        |u| u.host(),
        |u| {
            let guests = u.app.backend.devices();
            u.guests(&guests);
        },
        |u| u.network(),
        |u| u.background(),
        |u| u.applications(),
        |u| u.notice_history(),
    ],
    &[
        |u| u.identity(),
        #[cfg(not(target_os = "android"))]
        |u| u.keyboard(),
        |u| u.updates(),
        |u| u.problems(),
    ],
];
/// How everything looks.
const APPEARANCE: Columns = [
    &[|u| u.themes(), |u| u.accents()],
    &[
        |u| u.sizes(),
        |u| u.terminal_font(),
        |u| u.motion(),
        |u| u.graphics(),
    ],
];
const LANGUAGES: Columns = [&[|u| u.languages()], &[]];
/// What a card of a phone holds that can be looked for, whichever page it is on and also where it is hidden. A card that is
/// not a setting has nothing.
const fn of_card(card: CardId) -> &'static [Part] {
    match card {
        CardId::Service => &[|u| u.service()],
        CardId::Host => &[|u| u.host()],
        CardId::Identity => &[|u| u.identity()],
        // What they lead to is looked through itself.
        CardId::Appearance | CardId::Languages => &[],
        CardId::Background => &[|u| u.background()],
        CardId::Network => &[|u| u.network()],
        CardId::Updates => &[|u| u.updates()],
        CardId::Extensions => &[|u| u.extensions_card()],
        CardId::Phones | CardId::About | CardId::Risks | CardId::Credits | CardId::Notices => &[],
    }
}
/// The pages beside the settings, by what they say of themselves. The licences are left out: they hold every word.
const ELSEWHERE: &[(Page, Part)] = &[
    (Page::Diagnostics, |u| u.failures()),
    #[cfg(not(target_os = "android"))]
    (Page::Shortcuts, |u| u.shortcuts()),
    (Page::Extensions, |u| u.extensions()),
    (Page::Permissions, |u| u.permissions()),
    (Page::About, |u| {
        u.section(Page::About.name());
        u.support();
        u.section(t!("Credits"));
        u.risks();
        u.licences();
    }),
];

impl Ui<'_> {
    /// The page of this computer: its settings, or what was found among all there are.
    pub fn computer(&mut self) {
        self.seeker();
        let Some(sought) = self.sought() else {
            return self.columns(&COMPUTER);
        };
        let all = [COMPUTER, APPEARANCE, LANGUAGES].concat().concat();
        let found = self.found(all, &sought);
        // They have no column of their own here, and go where there is most room.
        let parts: Vec<_> = found.iter().map(|part| (None, *part)).collect();
        self.beside_each_other(&parts);
        self.elsewhere(&sought, found.is_empty());
    }
    pub fn appearance(&mut self) {
        if !self.app.backend.is_computer() {
            self.heading(t!("This phone"), Page::Appearance.name());
        }
        self.columns(&APPEARANCE);
    }
    pub fn languages_page(&mut self) {
        if !self.app.backend.is_computer() {
            self.heading(t!("This phone"), Page::Languages.name());
        }
        self.languages();
    }
    fn columns(&mut self, columns: &Columns) {
        let parts = columns.iter().enumerate();
        let parts: Vec<_> = parts
            .flat_map(|(n, parts)| parts.iter().map(move |part| (Some(n), *part)))
            .collect();
        self.beside_each_other(&parts);
    }
    /// Each part in its column, or in the shortest one, where there is room for two.
    fn beside_each_other(&mut self, parts: &[(Option<usize>, Part)]) {
        let all = self.area;
        let columns = match all.w >= 650. {
            true => all.columns::<2>(26.).to_vec(),
            false => vec![all],
        };
        // Where each column ends so far.
        let mut ends = vec![self.y; columns.len()];
        for (column, part) in parts {
            let shorter = (0..ends.len()).min_by(|a, b| ends[*a].total_cmp(&ends[*b]));
            let column = column.or(shorter).map_or(0, |n| n.min(ends.len() - 1));
            (self.area, self.y) = (columns[column], ends[column]);
            part(self);
            ends[column] = self.y;
        }
        self.area = all;
        self.y = ends.into_iter().fold(f32::MIN, f32::max);
    }
    /// On a phone: where what is looked for is written, and what was found. Whether something is looked for, in which case
    /// the cards are not to be shown.
    pub fn sought_on_phone(&mut self) -> bool {
        self.seeker();
        let Some(sought) = self.sought() else {
            return false;
        };
        let cards = CardId::ALL.into_iter().flat_map(of_card).copied();
        let pages = [APPEARANCE, LANGUAGES].concat().concat();
        let found = self.found(cards.chain(pages).collect(), &sought);
        for part in &found {
            part(self);
        }
        self.elsewhere(&sought, found.is_empty());
        true
    }
    /// The words that are looked for, if any are.
    fn sought(&self) -> Option<String> {
        let words = fold(&self.app.sought);
        (!words.trim().is_empty()).then_some(words)
    }
    fn found(&self, parts: Vec<Part>, sought: &str) -> Vec<Part> {
        let says = |part: &Part| self.says(*part, sought);
        parts.into_iter().filter(says).collect()
    }
    /// Whether `part` says every word of `sought`, in the person's language or in English.
    fn says(&self, part: Part, sought: &str) -> bool {
        let mut heard = self.app.view.heard.borrow_mut();
        let said = heard
            .entry(part as usize)
            .or_insert_with(|| self.hear(part));
        sought.split_whitespace().all(|word| said.contains(word))
    }
    /// What `part` says when it is drawn, which is done apart from the page.
    fn hear(&self, part: Part) -> Rc<str> {
        let (mut scene, mut ids) = (Scene::default(), Actions::default());
        let area = Rect::new(0., 0., self.area.w, 1e6);
        scene.reset_at(area, self.s.now());
        (scene.ui_scale, scene.text_scale) = (self.s.ui_scale, self.s.text_scale);
        let heard = RefCell::default();
        part(&mut Ui {
            area,
            heard: Some(&heard),
            ..Ui::new(&mut scene, &mut ids, self.app)
        });
        fold(&heard.into_inner()).into()
    }
    /// The pages that say it too, and what is said when nothing does.
    fn elsewhere(&mut self, sought: &str, alone: bool) {
        let here = |page: &Page| match page {
            Page::Extensions | Page::Permissions => self.app.backend.extensions().is_some(),
            #[cfg(not(target_os = "android"))]
            Page::Shortcuts => self.app.backend.is_computer(),
            _ => true,
        };
        let pages: Vec<Page> = (ELSEWHERE.iter())
            .filter(|(page, part)| here(page) && self.says(*part, sought))
            .map(|(page, _)| *page)
            .collect();
        if !pages.is_empty() {
            self.section(t!("On other pages"));
        } else if alone {
            self.y += 12.;
            self.text(t!("Nothing here says that."));
        }
        for page in pages {
            let name = self.say(page.name());
            self.group([(plain(format!("{name}  ›")), Action::Nav(page), false)]);
        }
    }
    /// Where what is looked for is written.
    fn seeker(&mut self) {
        self.y += 4.;
        let r = self.row(52.).inset(0., 4.);
        let sought = &self.app.sought;
        let clear = (!sought.is_empty()).then(|| r.at(r.w - 46., 0., 46., r.h));
        let words = r.at(44., 0., r.w - 44. - clear.map_or(12., |c| c.w), r.h);
        let writing = matches!(self.inline, Some((Field::Settings, _)));
        let hot = if writing {
            true
        } else {
            let id = self.ids.bind(Action::Edit(Field::Settings, sought.clone()));
            self.s.control(r, id);
            self.s.feedback.hovered == Some(id) || self.s.feedback.focused == Some(id)
        };
        let (edge, ink) = match hot {
            true => (self.p.gold, self.p.gold),
            false => (self.p.line, self.p.muted),
        };
        self.s.quad(r, 10., edge);
        self.s.quad(r.inset(1., 1.), 9., self.p.card);
        self.icon(r.at(3., 0., 44., r.h), "\u{f002}", ink);
        if let Some((Field::Settings, editor)) = self.inline.as_deref_mut() {
            let p = self.p;
            editor.paint(self.s, words.inset(0., 2.), 16., p.ink, p.card, p.selected);
        } else if sought.is_empty() {
            self.label(words, t!("Search the settings…"), 14., self.p.muted);
        } else {
            self.label(words, plain(sought), 16., self.p.ink);
        }
        if let Some(clear) = clear {
            let clear = clear.inset(4., 3.);
            self.surface(clear, Action::StopSeeking, self.p.card);
            self.icon(clear, "\u{f00d}", self.p.muted);
        }
    }
    /// Words this part is looked for with, which it does not say.
    pub fn known_as(&self, words: Sentence) {
        if self.heard.is_some() {
            self.written(&words.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PhoneFixture, press};
    use super::*;
    use xen::{Headless, KeyValue, Keystroke, NamedKey};

    fn phone() -> Headless<App> {
        let app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
        let mut window = Headless::new(app, 390, 810);
        window.app_mut().go(Page::Device);
        window.frame();
        window
    }
    fn offers(window: &Headless<App>, action: &Action) -> bool {
        let actions = &window.app().actions.current;
        actions.iter().any(|(_, offered)| offered == action)
    }
    fn look_for(window: &mut Headless<App>, words: &str) {
        press(
            window.app_mut(),
            Action::Edit(Field::Settings, String::new()),
        );
        window.frame();
        window.type_text(words);
        window.frame();
    }

    #[test]
    fn what_is_found_can_be_scrolled_while_it_is_looked_for() {
        let mut window = phone();
        look_for(&mut window, "theme");
        let app = window.app_mut();
        assert!(app.limit > 126., "it is longer than the window");
        // A desktop says that something was typed also when the field only moved.
        app.offset = 42.;
        app.handle_edit(Input::Type);
        assert_eq!(app.offset, 42.);
        window.wheel(100., 600., Scroll::Lines(2.));
        window.frame();
        let app = window.app();
        assert_eq!(app.offset, 126.);
        assert!(app.field.is_none(), "the keyboard of a phone goes");
        assert_eq!(app.sought, "theme");
    }

    #[test]
    fn a_setting_is_found_by_a_choice_of_it_and_changed_where_it_is_found() {
        let mut window = phone();
        let motion = || Action::Expand("motion".into());
        let scale = Action::Separate(true);
        look_for(&mut window, "reduc");
        assert!(offers(&window, &motion()), "a closed choice is looked into");
        assert!(!offers(&window, &scale));
        press(window.app_mut(), motion());
        press(window.app_mut(), Action::Motion(Motion::Reduced));
        assert_eq!(window.app().motion, Motion::Reduced);
        assert_eq!(window.app().sought, "reduc", "it is still looked for");
        window.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
        window.frame();
        assert!(window.app().sought.is_empty() && !offers(&window, &motion()));
    }

    #[test]
    fn every_word_counts_and_what_says_none_of_them_is_told() {
        let mut window = phone();
        look_for(&mut window, "larger ZOOM");
        assert!(offers(&window, &Action::Separate(true)));
        window.type_text(" battery");
        window.frame();
        assert!(!offers(&window, &Action::Separate(true)));
        assert!(!offers(&window, &Action::Expand("motion".into())));
        assert!(offers(&window, &Action::StopSeeking));
    }

    #[test]
    fn what_another_page_says_leads_there_and_back_ends_the_search_first() {
        let mut window = phone();
        look_for(&mut window, "crash reports");
        let there = Action::Nav(Page::Diagnostics);
        press(window.app_mut(), there);
        assert_eq!(window.app().page, Page::Diagnostics);
        let mut window = phone();
        look_for(&mut window, "motion");
        window.app_mut().back();
        assert!(window.app().field.is_none() && !window.app().sought.is_empty());
        window.app_mut().back();
        assert!(window.app().sought.is_empty() && window.app().page == Page::Device);
    }

    #[test]
    fn every_part_of_a_card_is_drawn_by_the_card() {
        // Whatever can be pressed among what is looked through can be pressed on the pages too, and the other way around.
        let mut app = App::new(Arc::new(PhoneFixture::default()), None).unwrap();
        for card in CardId::ALL {
            let mut pressed = |draw: &dyn Fn(&mut Ui<'_>)| {
                let (mut scene, mut ids) = (Scene::default(), Actions::default());
                let area = Rect::new(0., 0., 390., 1e6);
                scene.reset(area);
                app.view = Default::default();
                draw(&mut Ui {
                    area,
                    ..Ui::new(&mut scene, &mut ids, &app)
                });
                ids.current
            };
            let parts = of_card(card);
            if parts.is_empty() {
                continue;
            }
            let page = crate::layout::Page::Device;
            let whole = pressed(&|u| u.arrangeable(card, page, false, &[], &[]));
            let apart = pressed(&|u| parts.iter().for_each(|part| part(u)));
            assert!(whole == apart, "{card:?}");
        }
    }
}
