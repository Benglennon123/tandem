//! Glance: a link previewed in a floating card over its opener's page.
//!
//! Shift-clicking a link opens it in a Glance instead of a new tab, so a quick
//! look leaves the sidebar alone. The Glance owns a [`Tab`] that is in no space.
//! Dismissing it drops that page. Promoting it hands the same tab, with its live
//! page, to the sidebar just below the opener.
//!
//! At most one Glance is open per window. It belongs to the tab that opened it:
//! once that tab is no longer the one on screen, the Glance goes away.

use tandem_core::TabId;

use super::layout::Rect;
use super::tab::{NavState, Tab};
use crate::tokens::space;

/// Height of the card's header row: host, title and the two buttons.
pub const HEADER_HEIGHT: f64 = 40.0;
/// Widest the card grows, so a long line of text stays readable.
pub const MAX_WIDTH: f64 = 1040.0;
/// Space between the page sheet's edge and the card.
pub const INSET: f64 = space::S32;

/// One open Glance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glance {
    /// The tab whose page asked for the preview.
    pub opener: TabId,
    /// The previewed page. In no space until promoted.
    pub tab: Tab,
}

impl Glance {
    /// The site the card's header names: the host, without `www.`.
    #[must_use]
    pub fn host(&self) -> String {
        self.tab.host()
    }

    /// The page title for the header, or nothing while it matches the host.
    #[must_use]
    pub fn title(&self) -> String {
        let title = self.tab.title.trim();
        if title.is_empty() || title == self.host() {
            String::new()
        } else {
            title.to_owned()
        }
    }

    /// True while the previewed page is loading.
    #[must_use]
    pub fn loading(&self) -> bool {
        self.tab.nav.loading
    }
}

/// What opening a Glance did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened {
    /// The tab ID of the new preview's page.
    pub tab: TabId,
    /// The Glance it replaced, whose page should be dropped.
    pub replaced: Option<TabId>,
}

/// A Glance leaving the screen as a tab: put `tab` below `opener`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promotion {
    /// The tab that opened the Glance.
    pub opener: TabId,
    /// The previewed tab, with its current URL, title and favicon.
    pub tab: Tab,
}

/// A window's Glance, if one is open.
#[derive(Debug, Clone, Default)]
pub struct Glances {
    open: Option<Glance>,
}

impl Glances {
    /// The open Glance.
    #[must_use]
    pub fn current(&self) -> Option<&Glance> {
        self.open.as_ref()
    }

    /// True when a Glance is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// True when `tab` is the open Glance's page.
    #[must_use]
    pub fn holds(&self, tab: TabId) -> bool {
        self.open.as_ref().is_some_and(|g| g.tab.id == tab)
    }

    /// Opens `url` in a Glance over `opener`. A link inside a Glance replaces it
    /// and keeps the first opener, so promoting still lands below the real tab.
    pub fn open(&mut self, opener: TabId, url: impl Into<String>) -> Opened {
        let previous = self.open.take();
        let opener = match &previous {
            Some(g) if g.tab.id == opener => g.opener,
            _ => opener,
        };
        let mut tab = Tab::new(url, "");
        tab.nav.loading = true;
        let id = tab.id;
        self.open = Some(Glance { opener, tab });
        tracing::debug!(%opener, tab = %id, "glance opened");
        Opened {
            tab: id,
            replaced: previous.map(|g| g.tab.id),
        }
    }

    /// Closes the Glance. Returns its tab, whose page should be dropped.
    pub fn dismiss(&mut self) -> Option<TabId> {
        let tab = self.open.take()?.tab.id;
        tracing::debug!(%tab, "glance dismissed");
        Some(tab)
    }

    /// Closes the Glance to turn it into a real tab. The caller keeps its page.
    pub fn promote(&mut self) -> Option<Promotion> {
        let Glance { opener, mut tab } = self.open.take()?;
        tab.nav.loading = false;
        tracing::debug!(%opener, tab = %tab.id, "glance promoted to a tab");
        Some(Promotion { opener, tab })
    }

    /// Dismisses the Glance unless its opener is `active`, the tab on screen.
    /// Returns the dropped tab when it did.
    pub fn follow_active(&mut self, active: Option<TabId>) -> Option<TabId> {
        let opener = self.open.as_ref()?.opener;
        if active == Some(opener) {
            None
        } else {
            self.dismiss()
        }
    }

    /// Sets the preview's title. Returns true if it changed.
    pub fn set_title(&mut self, tab: TabId, title: &str) -> bool {
        self.update(tab, |t| {
            let changed = t.title != title;
            title.clone_into(&mut t.title);
            changed
        })
    }

    /// Sets the preview's URL after a link or redirect. Returns true if it changed.
    pub fn set_url(&mut self, tab: TabId, url: &str) -> bool {
        self.update(tab, |t| {
            let changed = t.url != url;
            url.clone_into(&mut t.url);
            changed
        })
    }

    /// Sets the preview's loading state. Returns true if it changed.
    pub fn set_nav(&mut self, tab: TabId, nav: NavState) -> bool {
        self.update(tab, |t| {
            let changed = t.nav != nav;
            t.nav = nav;
            changed
        })
    }

    /// Sets the preview's favicon, kept for when it becomes a tab.
    pub fn set_favicon(&mut self, tab: TabId, png: Vec<u8>) -> bool {
        self.update(tab, |t| {
            t.favicon = Some(png.into());
            false
        })
    }

    fn update(&mut self, tab: TabId, f: impl FnOnce(&mut Tab) -> bool) -> bool {
        match self.open.as_mut() {
            Some(g) if g.tab.id == tab => f(&mut g.tab),
            _ => false,
        }
    }
}

/// Where the card sits inside the page sheet, `content`, in the same coordinates.
/// Centered, inset from every edge, and no wider than [`MAX_WIDTH`].
#[must_use]
pub fn card_frame(content: Rect) -> Rect {
    let width = (content.width - 2.0 * INSET).clamp(0.0, MAX_WIDTH);
    let height = (content.height - 2.0 * INSET).max(0.0);
    Rect::new(
        content.x + (content.width - width) / 2.0,
        content.y + (content.height - height) / 2.0,
        width,
        height,
    )
}

/// Where the preview's page sits inside the card: below the header.
#[must_use]
pub fn page_frame(card: Rect) -> Rect {
    let header = HEADER_HEIGHT.min(card.height);
    Rect::new(0.0, header, card.width, card.height - header)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(glances: &mut Glances) -> (TabId, TabId) {
        let opener = TabId::new();
        let tab = glances.open(opener, "https://www.example.com/a").tab;
        (opener, tab)
    }

    #[test]
    fn opening_holds_a_loading_tab_for_the_url() {
        let mut glances = Glances::default();
        let (opener, tab) = opened(&mut glances);
        let g = glances.current().expect("open");
        assert_eq!(g.opener, opener);
        assert_eq!(g.tab.id, tab);
        assert_eq!(g.tab.url, "https://www.example.com/a");
        assert!(g.loading());
        assert!(glances.holds(tab));
        assert!(!glances.holds(opener));
    }

    #[test]
    fn header_names_the_host_and_a_distinct_title() {
        let mut glances = Glances::default();
        let (_, tab) = opened(&mut glances);
        let g = glances.current().expect("open");
        assert_eq!(g.host(), "example.com");
        assert_eq!(g.title(), "");
        assert!(glances.set_title(tab, "example.com"));
        assert_eq!(glances.current().expect("open").title(), "");
        assert!(glances.set_title(tab, "An example"));
        assert_eq!(glances.current().expect("open").title(), "An example");
        assert!(!glances.set_title(tab, "An example"));
    }

    #[test]
    fn updates_for_other_tabs_are_ignored() {
        let mut glances = Glances::default();
        let (opener, _) = opened(&mut glances);
        assert!(!glances.set_title(opener, "Nope"));
        assert!(!glances.set_url(opener, "https://other.test"));
        assert_eq!(glances.current().expect("open").tab.title, "");
    }

    #[test]
    fn url_and_loading_follow_the_page() {
        let mut glances = Glances::default();
        let (_, tab) = opened(&mut glances);
        assert!(glances.set_url(tab, "https://example.com/b"));
        assert!(!glances.set_url(tab, "https://example.com/b"));
        assert!(glances.set_nav(tab, NavState::default()));
        assert!(!glances.current().expect("open").loading());
    }

    #[test]
    fn dismiss_returns_the_page_to_drop() {
        let mut glances = Glances::default();
        let (_, tab) = opened(&mut glances);
        assert_eq!(glances.dismiss(), Some(tab));
        assert!(!glances.is_open());
        assert_eq!(glances.dismiss(), None);
    }

    #[test]
    fn promote_hands_over_the_same_tab_and_opener() {
        let mut glances = Glances::default();
        let (opener, tab) = opened(&mut glances);
        glances.set_title(tab, "Page");
        glances.set_favicon(tab, vec![1, 2, 3]);
        let p = glances.promote().expect("promoted");
        assert_eq!(p.opener, opener);
        assert_eq!(p.tab.id, tab);
        assert_eq!(p.tab.title, "Page");
        assert_eq!(p.tab.favicon.as_deref(), Some(&[1u8, 2, 3][..]));
        assert!(!p.tab.nav.loading);
        assert!(!glances.is_open());
        assert!(glances.promote().is_none());
    }

    #[test]
    fn a_link_inside_a_glance_replaces_it_and_keeps_the_opener() {
        let mut glances = Glances::default();
        let (opener, first) = opened(&mut glances);
        let next = glances.open(first, "https://example.com/next");
        assert_eq!(next.replaced, Some(first));
        assert_eq!(glances.current().expect("open").opener, opener);
        assert!(glances.holds(next.tab));
        assert!(!glances.holds(first));
    }

    #[test]
    fn a_new_opener_replaces_the_glance() {
        let mut glances = Glances::default();
        let (_, first) = opened(&mut glances);
        let other = TabId::new();
        let next = glances.open(other, "https://example.com/c");
        assert_eq!(next.replaced, Some(first));
        assert_eq!(glances.current().expect("open").opener, other);
    }

    #[test]
    fn leaving_the_opener_dismisses() {
        let mut glances = Glances::default();
        let (opener, tab) = opened(&mut glances);
        assert_eq!(glances.follow_active(Some(opener)), None);
        assert!(glances.is_open());
        assert_eq!(glances.follow_active(Some(TabId::new())), Some(tab));
        assert!(!glances.is_open());
        assert_eq!(glances.follow_active(None), None);
    }

    #[test]
    fn card_is_centered_inset_and_capped() {
        let content = Rect::new(100.0, 50.0, 2000.0, 900.0);
        let card = card_frame(content);
        assert!((card.width - MAX_WIDTH).abs() < f64::EPSILON);
        assert!((card.height - (900.0 - 2.0 * INSET)).abs() < f64::EPSILON);
        assert!((card.x - (100.0 + (2000.0 - MAX_WIDTH) / 2.0)).abs() < f64::EPSILON);
        assert!((card.y - (50.0 + INSET)).abs() < f64::EPSILON);

        let small = card_frame(Rect::new(0.0, 0.0, 600.0, 400.0));
        assert!((small.width - (600.0 - 2.0 * INSET)).abs() < f64::EPSILON);
        assert!((small.x - INSET).abs() < f64::EPSILON);

        let tiny = card_frame(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert!(tiny.width >= 0.0 && tiny.height >= 0.0);
    }

    #[test]
    fn page_sits_below_the_header() {
        let page = page_frame(Rect::new(32.0, 32.0, 800.0, 600.0));
        assert!((page.y - HEADER_HEIGHT).abs() < f64::EPSILON);
        assert!((page.height - (600.0 - HEADER_HEIGHT)).abs() < f64::EPSILON);
        assert!((page.width - 800.0).abs() < f64::EPSILON);
    }
}
