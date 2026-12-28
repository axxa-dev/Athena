//! Where the cards of the two pages that hold cards stand, as the person arranged them: which page each card is on, in what
//! order, and which are hidden. Kept as one line of text in the preferences, read back leniently: a card the line does not
//! name (one added in a later version) takes its default place, a name it does not know is skipped, and a line that cannot be
//! read at all is the default layout.

use crate::text::t;
use athena_api::Sentence;

/// The pages that hold cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Connect,
    Device,
}

impl Page {
    pub const ALL: [Page; 2] = [Page::Connect, Page::Device];

    pub fn id(self) -> &'static str {
        match self {
            Page::Connect => "connect",
            Page::Device => "device",
        }
    }

    fn index(self) -> usize {
        match self {
            Page::Connect => 0,
            Page::Device => 1,
        }
    }

    fn from_id(id: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|page| page.id() == id)
    }

    /// The other page, where "Move to" sends a card.
    pub fn other(self) -> Page {
        match self {
            Page::Connect => Page::Device,
            Page::Device => Page::Connect,
        }
    }
}

/// One card a person can move or hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CardId {
    Service,
    Host,
    /// The other phones this phone reaches; drawn only on a device that reaches any.
    Phones,
    Identity,
    Appearance,
    /// The way to the languages; drawn only where there are any.
    Languages,
    Background,
    /// How far this device reaches, where it listens and whether it is found; drawn only where those are chosen.
    Network,
    /// A newer Athena; drawn only where it is asked for.
    Updates,
    /// The way to the pages others make; drawn only where there can be any.
    Extensions,
    About,
    Risks,
    Credits,
    Notices,
}

impl CardId {
    pub const ALL: [CardId; 14] = [
        CardId::Service,
        CardId::Host,
        CardId::Phones,
        CardId::Identity,
        CardId::Appearance,
        CardId::Languages,
        CardId::Background,
        CardId::Network,
        CardId::Updates,
        CardId::Extensions,
        CardId::About,
        CardId::Risks,
        CardId::Credits,
        CardId::Notices,
    ];

    pub fn id(self) -> &'static str {
        match self {
            CardId::Service => "service",
            CardId::Host => "host",
            CardId::Phones => "phones",
            CardId::Identity => "identity",
            CardId::Appearance => "appearance",
            CardId::Languages => "languages",
            CardId::Background => "background",
            CardId::Network => "network",
            CardId::Updates => "updates",
            CardId::Extensions => "extensions",
            CardId::About => "about",
            CardId::Risks => "risks",
            CardId::Credits => "credits",
            CardId::Notices => "notices",
        }
    }

    /// What the card is called while the person arranges them.
    pub fn name(self) -> Sentence {
        match self {
            CardId::Service => t!("Privileged service"),
            CardId::Host => t!("Host"),
            CardId::Phones => t!("Other devices"),
            CardId::Identity => t!("Identity"),
            CardId::Appearance => t!("Appearance"),
            CardId::Languages => t!("Languages"),
            CardId::Background => t!("Background"),
            CardId::Network => t!("Network"),
            CardId::Updates => t!("Updates"),
            CardId::Extensions => t!("Extensions"),
            CardId::About => t!("About"),
            CardId::Risks => t!("Risks"),
            CardId::Credits => t!("Built with"),
            CardId::Notices => t!("Notices"),
        }
    }

    fn from_id(id: &str) -> Option<CardId> {
        CardId::ALL.into_iter().find(|card| card.id() == id)
    }

    /// The page a card is on until the person moves it.
    fn home(self) -> Page {
        match self {
            CardId::Service | CardId::Host | CardId::Phones => Page::Connect,
            _ => Page::Device,
        }
    }
}

/// The cards of each page in order, and those hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pages: [Vec<CardId>; 2],
    hidden: Vec<CardId>,
}

impl Default for Layout {
    /// Every card on its home page, in the order of [`CardId::ALL`]: the Device page in the order of Peersus's settings,
    /// About last.
    fn default() -> Self {
        let mut pages: [Vec<CardId>; 2] = [Vec::new(), Vec::new()];
        for card in CardId::ALL {
            pages[card.home().index()].push(card);
        }
        Layout {
            pages,
            hidden: Vec::new(),
        }
    }
}

impl Layout {
    /// The name the layout is kept under.
    pub const PREFERENCE: &'static str = "layout";

    /// The cards on `page`, in order, the hidden ones included.
    pub fn cards(&self, page: Page) -> &[CardId] {
        &self.pages[page.index()]
    }

    pub fn is_hidden(&self, card: CardId) -> bool {
        self.hidden.contains(&card)
    }

    pub fn page_of(&self, card: CardId) -> Page {
        Page::ALL
            .into_iter()
            .find(|page| self.cards(*page).contains(&card))
            .unwrap_or_else(|| card.home())
    }

    /// Put `card` at `index` of its page (clamped to the page).
    pub fn place(&mut self, card: CardId, index: usize) {
        let page = self.page_of(card).index();
        let cards = &mut self.pages[page];
        if let Some(at) = cards.iter().position(|c| *c == card) {
            cards.remove(at);
            let index = index.min(cards.len());
            cards.insert(index, card);
        }
    }

    /// Send `card` to the end of `page`.
    pub fn move_to(&mut self, card: CardId, page: Page) {
        for cards in &mut self.pages {
            cards.retain(|c| *c != card);
        }
        self.pages[page.index()].push(card);
    }

    pub fn set_hidden(&mut self, card: CardId, hidden: bool) {
        self.hidden.retain(|c| *c != card);
        if hidden {
            self.hidden.push(card);
        }
    }

    /// One line: `connect:service,host;device:identity,…;hidden:credits`.
    pub fn to_line(&self) -> String {
        let list = |cards: &[CardId]| {
            cards
                .iter()
                .map(|card| card.id())
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut parts: Vec<String> = Page::ALL
            .iter()
            .map(|page| format!("{}:{}", page.id(), list(self.cards(*page))))
            .collect();
        parts.push(format!("hidden:{}", list(&self.hidden)));
        parts.join(";")
    }

    /// The layout a line keeps; see the module's notes for what is forgiven.
    pub fn from_line(line: &str) -> Layout {
        let mut layout = Layout {
            pages: [Vec::new(), Vec::new()],
            hidden: Vec::new(),
        };
        for part in line.split(';') {
            let Some((name, cards)) = part.split_once(':') else {
                continue;
            };
            let cards = cards.split(',').filter_map(CardId::from_id);
            if name == "hidden" {
                for card in cards {
                    if !layout.hidden.contains(&card) {
                        layout.hidden.push(card);
                    }
                }
            } else if let Some(page) = Page::from_id(name) {
                for card in cards {
                    if !layout.pages.iter().any(|placed| placed.contains(&card)) {
                        layout.pages[page.index()].push(card);
                    }
                }
            }
        }
        // A card the line does not place goes home, at the place it has there by default.
        let default = Layout::default();
        for card in CardId::ALL {
            if !layout.pages.iter().any(|placed| placed.contains(&card)) {
                let home = card.home().index();
                let before = default.pages[home]
                    .iter()
                    .position(|c| *c == card)
                    .unwrap_or(0);
                let at = before.min(layout.pages[home].len());
                layout.pages[home].insert(at, card);
            }
        }
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_is_read_back_as_it_was_kept() {
        let mut layout = Layout::default();
        layout.move_to(CardId::Identity, Page::Connect);
        layout.place(CardId::Identity, 1);
        layout.set_hidden(CardId::Credits, true);
        let again = Layout::from_line(&layout.to_line());
        assert_eq!(again, layout);
        assert_eq!(
            again.cards(Page::Connect),
            &[
                CardId::Service,
                CardId::Identity,
                CardId::Host,
                CardId::Phones
            ]
        );
        assert!(again.is_hidden(CardId::Credits));
        assert_eq!(again.page_of(CardId::Identity), Page::Connect);
    }

    #[test]
    fn a_line_that_cannot_be_read_is_the_default_and_a_missing_card_goes_home() {
        assert_eq!(Layout::from_line("nonsense"), Layout::default());
        // A layout kept before the Languages card existed: it takes its default place on Device.
        let old = Layout::from_line(
            "connect:service,host;device:identity,appearance,background,about;hidden:",
        );
        assert_eq!(
            &old.cards(Page::Device)[..4],
            &[
                CardId::Identity,
                CardId::Appearance,
                CardId::Languages,
                CardId::Background
            ]
        );
        // A card named twice is placed once; Other devices, not named, takes its default place after Host.
        let twice = Layout::from_line("connect:service,service,host;device:service");
        assert_eq!(
            twice.cards(Page::Connect),
            &[CardId::Service, CardId::Host, CardId::Phones]
        );
        assert!(!twice.cards(Page::Device).contains(&CardId::Service));
    }

    #[test]
    fn a_card_is_placed_within_its_page_only() {
        let mut layout = Layout::default();
        layout.place(CardId::About, 0);
        assert_eq!(layout.cards(Page::Device)[0], CardId::About);
        layout.place(CardId::About, 99);
        assert_eq!(layout.cards(Page::Device).last(), Some(&CardId::About));
        assert_eq!(
            layout.cards(Page::Connect),
            &[CardId::Service, CardId::Host, CardId::Phones]
        );
    }
}
