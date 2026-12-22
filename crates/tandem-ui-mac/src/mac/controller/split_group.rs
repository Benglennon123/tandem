//! The block behind a split's two rows, which shows they go together. The
//! geometry is `model::layout::split_group`.
//!
//! While the split is on the page the two rows are one hole cut through to it,
//! and the block gives way to that.

use super::*;
use crate::model::Space;
use crate::model::layout::SpaceLayout;
use crate::model::split::SplitPair;

/// One split's block.
pub(super) struct GroupBlock {
    tabs: [TabId; 2],
    view: Retained<Surface>,
}

impl GroupBlock {
    /// True for the block of `pair`, whichever way round its panes are.
    fn is_of(&self, pair: &SplitPair) -> bool {
        self.tabs.into_iter().all(|t| pair.contains(t))
    }
}

impl PageViews {
    /// True when `tab`'s row is on a split's block.
    pub(super) fn is_grouped(&self, tab: TabId) -> bool {
        self.groups.iter().any(|b| b.tabs.contains(&tab))
    }
}

/// Gives each split `layout` groups its block on `page`, and drops the rest. A
/// new one fades in where it belongs, unless the page is `fresh`.
pub(super) fn sync_blocks(
    mtm: MainThreadMarker,
    page: &mut PageViews,
    layout: &SpaceLayout,
    fresh: bool,
) {
    page.groups.retain(|block| {
        let keep = layout.splits.iter().any(|p| block.is_of(p));
        if !keep {
            block.view.removeFromSuperview();
        }
        keep
    });
    for pair in &layout.splits {
        if page.groups.iter().any(|block| block.is_of(pair)) {
            continue;
        }
        let Some(at) = layout.split_block(pair.left()) else {
            continue;
        };
        let view = Surface::decoration(mtm, Fill::Group, radius::ROW);
        view.setFrame(ns_rect(at));
        // Behind the rows from the start: `hang` leaves a block in its parent as it is.
        super::sidebar::hang(&view, &page.view, true);
        if !fresh {
            style::appear(&view);
        }
        page.groups.push(GroupBlock {
            tabs: pair.tabs(),
            view,
        });
    }
}

impl State {
    /// Frames the blocks of one page behind their rows.
    pub(super) fn place_split_blocks(&self, page: &PageViews, space: &Space, layout: &SpaceLayout) {
        for block in &page.groups {
            let [tab, _] = block.tabs;
            let Some(at) = layout.split_block(tab) else {
                continue;
            };
            let parent = if layout.holds_still(SidebarItem::Tab(tab)) {
                &page.view
            } else {
                &page.list
            };
            super::sidebar::hang(&block.view, parent, true);
            block.view.setFrame(ns_rect(at));
            // In the strip no tab joins the page, so the block is its own sheet.
            block
                .view
                .set_fill(if self.on_top() && space.is_on_page(tab) {
                    Fill::Sheet
                } else {
                    Fill::Group
                });
        }
        self.show_split_blocks();
    }

    /// Hides the block of a split cut into the page, and of the one a dragged
    /// row is pulled out of, so it shows that letting go ends the split.
    pub(super) fn show_split_blocks(&self) {
        let out = self
            .drag
            .filter(|d| d.active && d.pulled_out)
            .and_then(|d| d.item.tab());
        for space in self.browser.spaces() {
            let Some(page) = self.ui.pages.get(&space.id()) else {
                continue;
            };
            for block in &page.groups {
                let cut = self.has_hole(space) && space.is_on_page(block.tabs[0]);
                let pulled = out.is_some_and(|t| block.tabs.contains(&t));
                block.view.setHidden(cut || pulled);
            }
        }
    }
}
