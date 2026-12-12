//! Glance: a link previewed in a floating card over its opener's page.
//!
//! Shift-clicking a link opens it in a Glance instead of a new tab, so a quick
//! look leaves the sidebar alone. The Glance owns a [`Tab`] that is in no space.
//! Dismissing it drops that page. Promoting it hands the same tab, with its live
//! page, to the sidebar just below the opener.
//!
//! At most one Glance is open per window. It belongs to the tab that opened it:
//! once that tab is no longer the one on screen, the Glance goes away.
//!
//! A Glance loads in a space's profile, the opener's space unless the human
//! picks another in the card's header. Picking a space of another profile loads
//! the page again there, since a page cannot change profile.

use tandem_core::TabId;

use super::layout::Rect;
use super::side_page::{self, PageReport, header_title};
use super::space::SpaceId;
use super::tab::Tab;
use crate::tokens::space;

/// Height of the card's header row: host, title and the two buttons.
pub const HEADER_HEIGHT: f64 = 40.0;
/// Widest the card grows, so a long line of text stays readable.
pub const MAX_WIDTH: f64 = 1040.0;
/// Share of the page sheet the card takes each way, so the page that opened it
/// shows all around and the Glance reads as a layer over it, not a new place.
pub const FILL: f64 = 0.85;
/// The least space between the page sheet's edge and the card, in a small window.
pub const INSET: f64 = space::S32;

/// One open Glance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glance {
    /// The tab whose page asked for the preview.
    pub opener: TabId,
    /// The previewed page. In no space until promoted.
    pub tab: Tab,
    /// The space whose profile the page loads in, and where "Open as tab" puts it.
    pub space: SpaceId,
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
        header_title(&self.tab)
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

/// What moving a Glance to another space did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    /// The page left behind in the old profile, to drop. None when the new
    /// space shares the profile and the page stays.
    pub dropped: Option<TabId>,
}

/// A Glance leaving the screen as a tab: put `tab` below `opener`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promotion {
    /// The tab that opened the Glance.
    pub opener: TabId,
    /// The previewed tab, with its current URL, title and favicon.
    pub tab: Tab,
    /// The space the tab goes to. Below `opener` when that is the opener's own.
    pub space: SpaceId,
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

    /// Opens `url` in a Glance over `opener`, loading in `space`. A link inside a
    /// Glance replaces it and keeps the first opener and the space picked, so
    /// promoting still lands below the real tab, in the same profile.
    pub fn open(&mut self, opener: TabId, space: SpaceId, url: impl Into<String>) -> Opened {
        let previous = self.open.take();
        let (opener, space) = match &previous {
            Some(g) if g.tab.id == opener => (g.opener, g.space),
            _ => (opener, space),
        };
        let mut tab = Tab::new(url, "");
        tab.nav.loading = true;
        let id = tab.id;
        self.open = Some(Glance { opener, tab, space });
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
        let Glance {
            opener,
            mut tab,
            space,
        } = self.open.take()?;
        tab.nav.loading = false;
        tracing::debug!(%opener, tab = %tab.id, "glance promoted to a tab");
        Some(Promotion { opener, tab, space })
    }

    /// Moves the Glance to `space`. With `reload`, for a space of another
    /// profile, the page starts again from its current address as a new tab, and
    /// the old page comes back to drop. Returns `None` when nothing changed.
    pub fn move_to(&mut self, space: SpaceId, reload: bool) -> Option<Moved> {
        let g = self.open.as_mut()?;
        if g.space == space {
            return None;
        }
        g.space = space;
        if !reload {
            tracing::debug!(tab = %g.tab.id, "glance moved to a space of the same profile");
            return Some(Moved { dropped: None });
        }
        let mut tab = Tab::new(g.tab.url.clone(), "");
        tab.nav.loading = true;
        let old = std::mem::replace(&mut g.tab, tab);
        tracing::debug!(old = %old.id, tab = %g.tab.id, "glance loads again in another profile");
        Some(Moved {
            dropped: Some(old.id),
        })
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

    /// Applies a report from the preview's page. Returns true when the header
    /// should change. Reports for other tabs are ignored.
    pub fn report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        match self.open.as_mut() {
            Some(g) if g.tab.id == tab => side_page::apply(&mut g.tab, report),
            _ => false,
        }
    }
}

/// Where the card sits inside the page sheet, `content`, in the same coordinates.
/// Centered, [`FILL`] of the sheet each way, at least [`INSET`] from every edge,
/// and no wider than [`MAX_WIDTH`].
#[must_use]
pub fn card_frame(content: Rect) -> Rect {
    let side = |length: f64| (length * FILL).min(length - 2.0 * INSET).max(0.0);
    let width = side(content.width).min(MAX_WIDTH);
    let height = side(content.height);
    Rect::new(
        content.x + (content.width - width) / 2.0,
        content.y + (content.height - height) / 2.0,
        width,
        height,
    )
}

/// How large the card starts as it opens, and ends as it closes, about the link.
pub const GROW_FROM: f64 = 0.92;

/// A scale and move of the card, in its own coordinates from its top left: a
/// point `(x, y)` goes to `(sx * x + ex, sy * y + ey)`. The card's motions are
/// all one of these, run on the render server, so the page never lays out again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardMotion {
    /// Horizontal scale.
    pub sx: f64,
    /// Vertical scale.
    pub sy: f64,
    /// Horizontal move, after the scale.
    pub ex: f64,
    /// Vertical move, after the scale, downward.
    pub ey: f64,
}

impl CardMotion {
    /// The card where it rests.
    pub const REST: Self = Self {
        sx: 1.0,
        sy: 1.0,
        ex: 0.0,
        ey: 0.0,
    };

    /// The card at [`GROW_FROM`] about the link the human clicked, `link`, in the
    /// same coordinates as `card`. A link outside the card pins the nearest point
    /// of its edge. Without one, the card grows from its center.
    #[must_use]
    pub fn from_link(card: Rect, link: Option<(f64, f64)>) -> Self {
        let (px, py) = link.map_or((card.width / 2.0, card.height / 2.0), |(x, y)| {
            (
                (x - card.x).clamp(0.0, card.width),
                (y - card.y).clamp(0.0, card.height),
            )
        });
        let s = GROW_FROM;
        Self {
            sx: s,
            sy: s,
            ex: (1.0 - s) * px,
            ey: (1.0 - s) * py,
        }
    }

    /// The card laid over `target`, in the same coordinates as `card`: how "Open
    /// as tab" grows it onto the page sheet.
    #[must_use]
    pub fn onto(card: Rect, target: Rect) -> Self {
        if card.width <= 0.0 || card.height <= 0.0 {
            return Self::REST;
        }
        Self {
            sx: target.width / card.width,
            sy: target.height / card.height,
            ex: target.x - card.x,
            ey: target.y - card.y,
        }
    }

    /// Where the motion puts a point of the card, in its own coordinates.
    #[must_use]
    pub fn apply(self, (x, y): (f64, f64)) -> (f64, f64) {
        (self.sx * x + self.ex, self.sy * y + self.ey)
    }

    /// The move a layer transform needs for this motion. A layer scales about
    /// its anchor, `anchor` in its own coordinates, and its y axis runs down only
    /// when `y_down`. `height` is the card's.
    #[must_use]
    pub fn layer_shift(self, anchor: (f64, f64), height: f64, y_down: bool) -> (f64, f64) {
        let ey = if y_down {
            self.ey
        } else {
            height * (1.0 - self.sy) - self.ey
        };
        (
            self.ex - anchor.0 + self.sx * anchor.0,
            ey - anchor.1 + self.sy * anchor.1,
        )
    }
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
    use crate::model::NavState;

    const HOME: SpaceId = SpaceId(0);
    const WORK: SpaceId = SpaceId(1);

    fn opened(glances: &mut Glances) -> (TabId, TabId) {
        let opener = TabId::new();
        let tab = glances.open(opener, HOME, "https://www.example.com/a").tab;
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
        assert!(glances.report(tab, PageReport::Title("example.com")));
        assert_eq!(glances.current().expect("open").title(), "");
        assert!(glances.report(tab, PageReport::Title("An example")));
        assert_eq!(glances.current().expect("open").title(), "An example");
        assert!(!glances.report(tab, PageReport::Title("An example")));
    }

    #[test]
    fn updates_for_other_tabs_are_ignored() {
        let mut glances = Glances::default();
        let (opener, _) = opened(&mut glances);
        assert!(!glances.report(opener, PageReport::Title("Nope")));
        assert!(!glances.report(opener, PageReport::Url("https://other.test")));
        assert_eq!(glances.current().expect("open").tab.title, "");
    }

    #[test]
    fn url_and_loading_follow_the_page() {
        let mut glances = Glances::default();
        let (_, tab) = opened(&mut glances);
        assert!(glances.report(tab, PageReport::Url("https://example.com/b")));
        assert!(!glances.report(tab, PageReport::Url("https://example.com/b")));
        assert!(glances.report(tab, PageReport::Nav(NavState::default())));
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
        glances.report(tab, PageReport::Title("Page"));
        glances.report(tab, PageReport::Favicon(vec![1, 2, 3]));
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
        glances.move_to(WORK, false);
        let next = glances.open(first, HOME, "https://example.com/next");
        assert_eq!(next.replaced, Some(first));
        assert_eq!(glances.current().expect("open").opener, opener);
        assert_eq!(glances.current().expect("open").space, WORK);
        assert!(glances.holds(next.tab));
        assert!(!glances.holds(first));
    }

    #[test]
    fn a_new_opener_replaces_the_glance() {
        let mut glances = Glances::default();
        let (_, first) = opened(&mut glances);
        let other = TabId::new();
        let next = glances.open(other, WORK, "https://example.com/c");
        assert_eq!(next.replaced, Some(first));
        assert_eq!(glances.current().expect("open").opener, other);
        assert_eq!(glances.current().expect("open").space, WORK);
    }

    #[test]
    fn opens_in_the_space_it_is_given() {
        let mut glances = Glances::default();
        let (opener, _) = opened(&mut glances);
        assert_eq!(glances.current().expect("open").space, HOME);
        let p = glances.promote().expect("promoted");
        assert_eq!((p.opener, p.space), (opener, HOME));
    }

    #[test]
    fn moving_within_a_profile_keeps_the_page() {
        let mut glances = Glances::default();
        let (_, tab) = opened(&mut glances);
        assert_eq!(glances.move_to(HOME, false), None);
        assert_eq!(glances.move_to(WORK, false), Some(Moved { dropped: None }));
        assert!(glances.holds(tab));
        assert_eq!(glances.promote().expect("promoted").space, WORK);
    }

    #[test]
    fn moving_to_another_profile_loads_the_page_again() {
        let mut glances = Glances::default();
        let (opener, tab) = opened(&mut glances);
        glances.report(tab, PageReport::Url("https://example.com/later"));
        glances.report(tab, PageReport::Nav(NavState::default()));
        let moved = glances.move_to(WORK, true).expect("moved");
        assert_eq!(moved.dropped, Some(tab));
        let g = glances.current().expect("open");
        assert_ne!(g.tab.id, tab);
        assert_eq!(g.tab.url, "https://example.com/later");
        assert!(g.loading());
        assert_eq!((g.opener, g.space), (opener, WORK));
        assert!(!glances.holds(tab));
    }

    #[test]
    fn moving_with_nothing_open_does_nothing() {
        assert_eq!(Glances::default().move_to(WORK, true), None);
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
        assert!((card.height - 900.0 * FILL).abs() < 1e-9);
        assert!((card.x - (100.0 + (2000.0 - MAX_WIDTH) / 2.0)).abs() < f64::EPSILON);
        assert!((card.y - (50.0 + 900.0 * (1.0 - FILL) / 2.0)).abs() < 1e-9);

        // A usual window: the page shows all around the card.
        let usual = card_frame(Rect::new(0.0, 0.0, 960.0, 760.0));
        assert!((usual.width - 960.0 * FILL).abs() < 1e-9);
        assert!(usual.x > 2.0 * INSET);

        // A small window keeps the least inset instead.
        let small = card_frame(Rect::new(0.0, 0.0, 400.0, 300.0));
        assert!((small.width - (400.0 - 2.0 * INSET)).abs() < f64::EPSILON);
        assert!((small.x - INSET).abs() < f64::EPSILON);

        let tiny = card_frame(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert!(tiny.width >= 0.0 && tiny.height >= 0.0);
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    #[test]
    fn the_card_grows_from_the_link() {
        let card = Rect::new(100.0, 50.0, 800.0, 600.0);
        let m = CardMotion::from_link(card, Some((300.0, 150.0)));
        // The link's point stays put, everything else draws in toward it.
        assert!(near(m.apply((200.0, 100.0)), (200.0, 100.0)));
        let corner = m.apply((800.0, 600.0));
        assert!(corner.0 < 800.0 && corner.1 < 600.0);
        assert!((m.sx - GROW_FROM).abs() < f64::EPSILON);
    }

    #[test]
    fn a_link_outside_the_card_pins_its_edge_and_none_its_center() {
        let card = Rect::new(100.0, 50.0, 800.0, 600.0);
        let left = CardMotion::from_link(card, Some((20.0, 300.0)));
        assert!(near(left.apply((0.0, 250.0)), (0.0, 250.0)));
        let center = CardMotion::from_link(card, None);
        assert!(near(center.apply((400.0, 300.0)), (400.0, 300.0)));
    }

    #[test]
    fn open_as_tab_lays_the_card_over_the_page() {
        let card = Rect::new(100.0, 50.0, 800.0, 600.0);
        let page = Rect::new(0.0, 0.0, 1000.0, 700.0);
        let m = CardMotion::onto(card, page);
        // The card's corners, in its own coordinates, land on the page's corners
        // in the card's.
        assert!(near(m.apply((0.0, 0.0)), (-100.0, -50.0)));
        assert!(near(m.apply((800.0, 600.0)), (900.0, 650.0)));
        assert_eq!(
            CardMotion::onto(Rect::new(0.0, 0.0, 0.0, 10.0), page),
            CardMotion::REST
        );
    }

    /// What a layer draws a point at, given the transform `layer_shift` makes.
    fn through_layer(
        m: CardMotion,
        anchor: (f64, f64),
        height: f64,
        y_down: bool,
        p: (f64, f64),
    ) -> (f64, f64) {
        let (tx, ty) = m.layer_shift(anchor, height, y_down);
        // The point in layer coordinates, scaled about the anchor, then moved.
        let ly = if y_down { p.1 } else { height - p.1 };
        let x = anchor.0 + m.sx * (p.0 - anchor.0) + tx;
        let y = anchor.1 + m.sy * (ly - anchor.1) + ty;
        (x, if y_down { y } else { height - y })
    }

    #[test]
    fn the_layer_draws_the_motion_whichever_way_its_axis_runs() {
        let card = Rect::new(100.0, 50.0, 800.0, 600.0);
        let motions = [
            CardMotion::from_link(card, Some((300.0, 150.0))),
            CardMotion::onto(card, Rect::new(0.0, 0.0, 1000.0, 700.0)),
            CardMotion::REST,
        ];
        for m in motions {
            for anchor in [(0.0, 0.0), (400.0, 300.0)] {
                for y_down in [true, false] {
                    for p in [(0.0, 0.0), (800.0, 600.0), (120.0, 480.0)] {
                        let got = through_layer(m, anchor, 600.0, y_down, p);
                        assert!(near(got, m.apply(p)), "{m:?} {anchor:?} {y_down} {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn page_sits_below_the_header() {
        let page = page_frame(Rect::new(32.0, 32.0, 800.0, 600.0));
        assert!((page.y - HEADER_HEIGHT).abs() < f64::EPSILON);
        assert!((page.height - (600.0 - HEADER_HEIGHT)).abs() < f64::EPSILON);
        assert!((page.width - 800.0).abs() < f64::EPSILON);
    }
}
