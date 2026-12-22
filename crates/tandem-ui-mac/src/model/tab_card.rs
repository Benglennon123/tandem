//! The card beside a tab row the pointer rests on: when it comes and goes, what
//! it offers and where its parts sit.
//!
//! [`TabCard`] is the timing. The AppKit layer runs the clock: it starts the
//! timer a change asks for and reports back with its generation. The card waits
//! while the pointer crosses other rows on its way to it.
//!
//! The idea comes from the tab hover card in Ardia
//! (<https://github.com/ardia-browser/ardia>).

use tandem_core::TabId;

use super::browser::Browser;
use super::layout::{ChromeLayout, Rect};
use super::sidebar::SidebarSide;
use super::tab::Tab;
use super::tab_menu::TabAction;
use crate::tokens::{space, tab_card as token, text};

/// A timer to start: its generation, and seconds to wait.
pub type Wait = (u64, f64);

/// Where a hover has come to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    /// The pointer rests on this tab.
    Resting(TabId),
    /// The card shows for this tab.
    Shown(TabId),
    /// The card shows, but the pointer left its row and is not on the card yet.
    Leaving(TabId),
    /// A press or scroll ended the card. This tab brings none until the pointer
    /// leaves it.
    Quiet(TabId),
}

/// The hover card's timing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TabCard {
    phase: Phase,
    /// The tab row under the pointer.
    over: Option<TabId>,
    generation: u64,
}

impl TabCard {
    /// The tab the card shows for.
    #[must_use]
    pub fn shown(&self) -> Option<TabId> {
        match self.phase {
            Phase::Shown(tab) | Phase::Leaving(tab) => Some(tab),
            _ => None,
        }
    }

    fn go(&mut self, phase: Phase) {
        self.phase = phase;
        self.generation += 1;
    }

    fn rest(&mut self) -> Option<Wait> {
        self.go(self.over.map_or(Phase::Idle, Phase::Resting));
        self.over.map(|_| (self.generation, token::DELAY))
    }

    /// The pointer is over the row of `tab`, or over none. `toward` is true when
    /// it is heading for the card.
    pub fn hover(&mut self, tab: Option<TabId>, toward: bool) -> Option<Wait> {
        let moved = tab != self.over;
        self.over = tab;
        match self.phase {
            Phase::Shown(shown) if tab == Some(shown) => None,
            // On the card already. The sidebar's own exit can come after that.
            Phase::Shown(_) if !moved => None,
            Phase::Leaving(shown) if tab == Some(shown) => {
                self.go(Phase::Shown(shown));
                None
            }
            Phase::Shown(shown) if toward => {
                self.go(Phase::Leaving(shown));
                Some((self.generation, token::LEAVE))
            }
            Phase::Leaving(_) if toward || !moved => None,
            Phase::Resting(_) | Phase::Quiet(_) | Phase::Idle if !moved => None,
            _ => self.rest(),
        }
    }

    /// The pointer came onto the card, or left it.
    pub fn on_card(&mut self, on: bool) {
        if let Some(tab) = self.shown() {
            self.over = None;
            self.go(if on { Phase::Shown(tab) } else { Phase::Idle });
        }
    }

    /// The timer for `generation` ran out. The card shows, or it goes and the
    /// row under the pointer starts its own wait.
    pub fn fire(&mut self, generation: u64) -> Option<Wait> {
        if generation != self.generation {
            return None;
        }
        match self.phase {
            Phase::Resting(tab) => {
                self.go(Phase::Shown(tab));
                None
            }
            Phase::Leaving(_) => self.rest(),
            _ => None,
        }
    }

    /// Something else took over, such as a press or a scroll.
    pub fn dismiss(&mut self) {
        self.go(self.over.map_or(Phase::Idle, Phase::Quiet));
    }
}

/// True when a move by `dx`, `dy` heads from the sidebar to the card beside it.
#[must_use]
pub fn heads_for_card(side: SidebarSide, dx: f64, dy: f64) -> bool {
    let (along, across) = match side {
        SidebarSide::Left => (dx, dy),
        SidebarSide::Right => (-dx, dy),
        SidebarSide::Top => (dy, dx),
    };
    along > 0.0 && along >= across.abs() * token::AIM
}

/// A button on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardButton {
    /// Its word.
    pub word: &'static str,
    /// Its SF Symbol.
    pub icon: &'static str,
    /// What it does to the tab.
    pub action: TabAction,
}

/// What the card offers for `tab`. Empty for a tab with nothing to offer, which
/// gets no card.
#[must_use]
pub fn card_buttons(browser: &Browser, tab: TabId) -> Vec<CardButton> {
    let button = |word, icon, action| CardButton { word, icon, action };
    let mut out = Vec::new();
    let Some((section, _)) = browser.position(tab) else {
        return out;
    };
    if !section.holds_agents() && !section.is_window_wide() {
        out.push(if section.keeps_tabs() {
            button("Unpin", "pin.slash", TabAction::Unpin)
        } else {
            button("Pin", "pin", TabAction::Pin)
        });
        if browser.can_add_essential(tab) {
            out.push(button(
                "Essential",
                "square.grid.2x2",
                TabAction::AddEssential,
            ));
        }
    }
    let active = browser.active_tab().map(|t| t.id);
    if browser.split_of(tab).is_some() {
        out.push(button("Unsplit", "rectangle", TabAction::Unsplit));
    } else if active != Some(tab) && active.is_some() && browser.split_partner(tab) == active {
        out.push(button("Split", "rectangle.split.2x1", TabAction::Split));
    }
    if section.keeps_tabs() && browser.tab(tab).is_some_and(Tab::left_pinned_page) {
        out.push(button(
            "Reset",
            "arrow.uturn.backward",
            TabAction::BackToPinned,
        ));
    }
    out
}

/// Where the card's parts sit, in the card.
#[derive(Debug, Clone, PartialEq)]
pub struct CardLayout {
    /// The card's height. It is always `tab-card-width` wide.
    pub height: f64,
    /// The site icon.
    pub icon: Rect,
    /// The tab's title.
    pub title: Rect,
    /// The site under it.
    pub site: Rect,
    /// The buttons, left to right.
    pub buttons: Vec<Rect>,
}

impl CardLayout {
    /// Lays out a card with `count` buttons.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn new(count: usize) -> Self {
        let pad = space::S12;
        let inner = token::WIDTH - 2.0 * pad;
        let icon = Rect::new(pad, pad, token::ICON, token::ICON);
        let x = icon.max_x() + space::S8;
        let title = Rect::new(x, pad, token::WIDTH - pad - x, text::BODY.line);
        let site = Rect::new(x, title.max_y(), title.width, text::SMALL.line);
        let top = site.max_y() + space::S12;
        let n = count.max(1) as f64;
        let width = (inner - (n - 1.0) * space::S4) / n;
        let buttons = (0..count)
            .map(|i| {
                let x = pad + i as f64 * (width + space::S4);
                Rect::new(x, top, width, token::BUTTON)
            })
            .collect();
        Self {
            height: top + token::BUTTON + pad,
            icon,
            title,
            site,
            buttons,
        }
    }

    /// The button at `x`, `y` in the card.
    #[must_use]
    pub fn button_at(&self, x: f64, y: f64) -> Option<usize> {
        self.buttons.iter().position(|b| b.contains(x, y))
    }

    /// The card's frame in a window `width` by `height`, beside the row at `row`
    /// in the window. It stays inside the window.
    #[must_use]
    pub fn frame(
        &self,
        chrome: &ChromeLayout,
        side: SidebarSide,
        row: Rect,
        (width, height): (f64, f64),
    ) -> Rect {
        let gap = space::S8;
        let (x, y) = match side {
            SidebarSide::Left => (chrome.sidebar.max_x() + gap, row.y),
            SidebarSide::Right => (chrome.sidebar.x - gap - token::WIDTH, row.y),
            SidebarSide::Top => (row.x, chrome.sidebar.max_y() + gap),
        };
        let fit = |at: f64, size: f64, room: f64| at.min(room - size - gap).max(gap);
        Rect::new(
            fit(x, token::WIDTH, width).round(),
            fit(y, self.height, height).round(),
            token::WIDTH,
            self.height,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown_on(tab: TabId) -> TabCard {
        let mut c = TabCard::default();
        let (timer, _) = c.hover(Some(tab), false).unwrap();
        assert_eq!(c.fire(timer), None);
        assert_eq!(c.shown(), Some(tab));
        c
    }

    #[test]
    fn a_card_comes_once_the_pointer_rests() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut c = TabCard::default();
        let (first, wait) = c.hover(Some(a), false).unwrap();
        assert!((wait - token::DELAY).abs() < 1e-9);
        assert_eq!(c.hover(Some(a), false), None, "the clock runs on");
        let (second, _) = c.hover(Some(b), true).unwrap();
        assert_eq!(c.fire(first), None);
        assert_eq!(c.shown(), None, "passing over brings nothing");
        c.fire(second);
        assert_eq!(c.shown(), Some(b));
    }

    #[test]
    fn it_waits_while_the_pointer_crosses_other_rows_to_reach_it() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut c = shown_on(a);
        let (leave, wait) = c.hover(Some(b), true).unwrap();
        assert!((wait - token::LEAVE).abs() < 1e-9);
        assert_eq!(c.hover(None, true), None);
        assert_eq!(c.shown(), Some(a));
        c.on_card(true);
        assert_eq!(c.fire(leave), None);
        assert_eq!(c.shown(), Some(a), "it made it");
        c.on_card(false);
        assert_eq!(c.shown(), None);
    }

    #[test]
    fn it_goes_when_the_pointer_goes_elsewhere() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut c = shown_on(a);
        let (next, _) = c.hover(Some(b), false).unwrap();
        assert_eq!(c.shown(), None);
        c.fire(next);
        assert_eq!(c.shown(), Some(b));
        // Heading for the card, then stopping short of it on another row.
        let (leave, _) = c.hover(Some(a), true).unwrap();
        let (next, _) = c.fire(leave).unwrap();
        assert_eq!(c.shown(), None);
        c.fire(next);
        assert_eq!(c.shown(), Some(a));
        // Back on its own row in time.
        let (leave, _) = c.hover(None, true).unwrap();
        assert_eq!(c.hover(Some(a), false), None);
        assert_eq!(c.fire(leave), None);
        assert_eq!(c.shown(), Some(a));
    }

    #[test]
    fn a_press_ends_it_until_the_pointer_leaves_the_row() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut c = shown_on(a);
        c.dismiss();
        assert_eq!(c.shown(), None);
        assert_eq!(c.hover(Some(a), false), None);
        assert!(c.hover(Some(b), false).is_some());
        assert!(c.hover(Some(a), false).is_some());
    }

    #[test]
    fn heading_for_the_card_follows_the_side() {
        assert!(heads_for_card(SidebarSide::Left, 4.0, 3.0));
        assert!(!heads_for_card(SidebarSide::Left, 1.0, 9.0));
        assert!(!heads_for_card(SidebarSide::Left, -4.0, 0.0));
        assert!(heads_for_card(SidebarSide::Right, -4.0, 0.0));
        assert!(heads_for_card(SidebarSide::Top, 1.0, 4.0));
    }

    fn words(b: &Browser, tab: TabId) -> Vec<&'static str> {
        card_buttons(b, tab).iter().map(|c| c.word).collect()
    }

    #[test]
    fn it_offers_pin_essential_and_split() {
        let mut b = Browser::new("Home");
        let x = b.open_tab("https://a.test/", "A");
        let y = b.open_tab("https://b.test/", "B");
        b.activate(x).unwrap();
        assert_eq!(words(&b, y), ["Pin", "Essential", "Split"]);
        assert_eq!(
            words(&b, x),
            ["Pin", "Essential"],
            "nothing to sit beside itself"
        );
        b.set_pinned(y, true).unwrap();
        assert_eq!(words(&b, y), ["Unpin", "Essential", "Split"]);
        b.split(x, y).unwrap();
        assert_eq!(words(&b, x), ["Pin", "Essential", "Unsplit"]);
        assert_eq!(words(&b, y), ["Unpin", "Essential", "Unsplit"]);
    }

    #[test]
    fn a_pinned_tab_away_from_its_page_offers_reset() {
        let mut b = Browser::new("Home");
        let x = b.open_tab("https://a.test/", "A");
        b.set_pinned(x, true).unwrap();
        assert_eq!(words(&b, x), ["Unpin", "Essential"]);
        b.set_pinned_url(x, "https://other.test/").unwrap();
        assert_eq!(words(&b, x), ["Unpin", "Essential", "Reset"]);
    }

    #[test]
    fn a_full_grid_offers_no_essential() {
        let mut b = Browser::new("Home");
        for i in 0..crate::model::MAX_ESSENTIALS {
            let t = b.open_tab(format!("https://e{i}.test/"), "");
            b.add_essential(t, usize::MAX).unwrap();
        }
        let x = b.open_tab("https://a.test/", "A");
        b.activate(x).unwrap();
        assert_eq!(words(&b, x), ["Pin"]);
    }

    #[test]
    fn an_agent_tab_only_splits_and_only_with_yours() {
        let mut b = Browser::new("Home");
        let x = b.open_tab("https://a.test/", "A");
        let one = b.open_agent_tab("claude", "https://d.test/", "");
        let two = b.open_agent_tab("claude", "https://e.test/", "");
        b.activate(x).unwrap();
        assert_eq!(words(&b, one), ["Split"]);
        b.activate(two).unwrap();
        assert!(words(&b, one).is_empty());
    }

    #[test]
    fn its_buttons_share_the_width() {
        let l = CardLayout::new(2);
        let (a, b) = (l.buttons[0], l.buttons[1]);
        assert_eq!(a.width, b.width);
        assert!((b.max_x() - (token::WIDTH - space::S12)).abs() < 1e-9);
        assert_eq!(l.button_at(a.x + 1.0, a.y + 1.0), Some(0));
        assert_eq!(l.button_at(b.x + 1.0, b.y + 1.0), Some(1));
        assert_eq!(l.button_at(a.max_x() + 1.0, a.y + 1.0), None);
        assert_eq!(l.height, a.max_y() + space::S12);
    }

    #[test]
    fn a_late_exit_from_the_sidebar_keeps_the_card_under_the_pointer() {
        let tab = TabId::new();
        let mut card = TabCard::default();
        let (generation, _) = card.hover(Some(tab), false).unwrap();
        card.fire(generation);
        card.on_card(true);
        assert_eq!(card.hover(None, true), None);
        assert_eq!(card.shown(), Some(tab));
        card.on_card(false);
        assert_eq!(card.shown(), None);
    }
}
