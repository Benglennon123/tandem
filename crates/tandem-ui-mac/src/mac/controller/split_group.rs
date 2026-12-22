//! The card behind a split's two rows, which shows they go together. The
//! geometry is `model::layout::split_group`.
//!
//! The active row is a hole cut through to the page, so the card has the same
//! hole and never tints it.

use objc2_core_graphics::CGMutablePath;
use objc2_quartz_core::{CAShapeLayer, kCAFillRuleEvenOdd};

use super::*;
use crate::mac::path::cg_path;
use crate::model::layout::SpaceLayout;
use crate::model::split::SplitPair;
use crate::tokens::split::GROUP_RADIUS;

/// One split's card, in a window as wide as the sidebar that carries the hole.
pub(super) struct GroupCard {
    tabs: [TabId; 2],
    window: Retained<Surface>,
    card: Retained<Surface>,
    mask: Retained<CAShapeLayer>,
}

impl GroupCard {
    fn new(mtm: MainThreadMarker, pair: SplitPair) -> Self {
        let window = Surface::decoration(mtm, Fill::Clear, 0.0);
        let card = Surface::decoration(mtm, Fill::Group, GROUP_RADIUS);
        card.set_outline(Some(Outline {
            color: Color::Rule,
            width: HAIRLINE,
        }));
        window.addSubview(&card);
        let mask = CAShapeLayer::new();
        // SAFETY: reading an immutable framework constant.
        mask.setFillRule(unsafe { kCAFillRuleEvenOdd });
        Self {
            tabs: pair.tabs(),
            window,
            card,
            mask,
        }
    }

    /// True for the card of `pair`, whichever way round its panes are.
    fn is_of(&self, pair: &SplitPair) -> bool {
        self.tabs.into_iter().all(|t| pair.contains(t))
    }

    /// Frames the card at `at` in a page `width` wide, open along `hole`, the
    /// active row, if that is on it.
    fn place(&self, at: Rect, width: f64, hole: Option<(Rect, SidebarSide)>) {
        self.window
            .setFrame(ns_rect(Rect::new(0.0, at.y, width, at.height)));
        self.card
            .setFrame(ns_rect(Rect::new(at.x, 0.0, at.width, at.height)));
        let Some((row, side)) = hole else {
            self.window.set_mask(None);
            return;
        };
        let path = CGMutablePath::new();
        let whole = ns_rect(Rect::new(0.0, 0.0, width, at.height));
        let hole = cg_path(&layout::hole_path(row.offset(0.0, -at.y), side, width), 1.0);
        // SAFETY: null transforms are allowed and mean identity, and the path is ours.
        unsafe {
            CGMutablePath::add_rect(Some(&path), std::ptr::null(), whole);
            CGMutablePath::add_path(Some(&path), std::ptr::null(), Some(&hole));
        }
        self.mask.setPath(Some(&path));
        self.window.set_mask(Some(&self.mask));
    }
}

/// Gives each split `layout` groups its card on `page`, and drops the rest. A
/// new one fades in where it belongs, unless the page is `fresh`.
pub(super) fn sync_cards(
    mtm: MainThreadMarker,
    page: &mut PageViews,
    layout: &SpaceLayout,
    width: f64,
    fresh: bool,
) {
    page.groups.retain(|card| {
        let keep = layout.splits.iter().any(|p| card.is_of(p));
        if !keep {
            card.window.removeFromSuperview();
        }
        keep
    });
    for pair in &layout.splits {
        if page.groups.iter().any(|card| card.is_of(pair)) {
            continue;
        }
        let Some(at) = layout.split_card(pair.left()) else {
            continue;
        };
        let card = GroupCard::new(mtm, *pair);
        card.place(at, width, None);
        // Behind the rows from the start: `hang` leaves a card in its parent as it is.
        super::sidebar::hang(&card.window, &page.view, true);
        if !fresh {
            style::appear(&card.window);
        }
        page.groups.push(card);
    }
}

impl State {
    /// Frames the cards of one page behind their rows. `row` is the active row,
    /// where it is cut into the page.
    pub(super) fn place_split_cards(
        &self,
        page: &PageViews,
        layout: &SpaceLayout,
        row: Option<Rect>,
        width: f64,
    ) {
        for card in &page.groups {
            let [tab, mate] = card.tabs;
            let Some(at) = layout.split_card(tab) else {
                continue;
            };
            let parent = if layout.holds_still(SidebarItem::Tab(tab)) {
                &page.view
            } else {
                &page.list
            };
            super::sidebar::hang(&card.window, parent, true);
            let on_card = [tab, mate]
                .into_iter()
                .any(|t| row.is_some() && layout.rect_of(SidebarItem::Tab(t)) == row);
            let hole = row.filter(|_| on_card).map(|r| (r, self.sidebar.side()));
            card.place(at, width, hole);
        }
        self.show_pulled_out();
    }

    /// Hides the card of the group a dragged row is pulled out of, so it shows
    /// that letting go ends the split.
    pub(super) fn show_pulled_out(&self) {
        let out = self
            .drag
            .filter(|d| d.active && d.pulled_out)
            .and_then(|d| d.item.tab());
        for card in self.ui.pages.values().flat_map(|p| &p.groups) {
            card.window
                .setHidden(out.is_some_and(|t| card.tabs.contains(&t)));
        }
    }
}
