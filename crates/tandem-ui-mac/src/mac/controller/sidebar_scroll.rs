//! Scrolling the sidebar's tab list once its rows run past the foot. The
//! offsets are `model::sidebar_scroll`, the geometry `SpaceLayout::scrolled`.

use super::*;
use crate::tokens::tab_slope;

impl State {
    /// Where the visible part of the tab list ends, in page coordinates: above
    /// the Closed row and any Closed list unfolded over the tabs.
    pub(super) fn list_bottom(&self, width: f64, height: f64) -> f64 {
        let foot = self.foot_for(width, height);
        let closed = self.closed_row_room(width, foot.top);
        let bottom = (foot.top - closed).max(0.0);
        (bottom - self.closed_list_height(width, (bottom - SPACE_TOP).max(0.0))).max(0.0)
    }

    /// The farthest the active space's list scrolls.
    fn list_max_scroll(&self) -> f64 {
        let (width, height) = self.sidebar_size();
        let space = self.browser.active_space();
        layout::layout_space(space, self.browser.essentials(), width)
            .max_scroll(self.list_bottom(width, height))
    }

    /// A vertical scroll over the sidebar moves the active space's tab list.
    /// False in the tab strip, which scrolls across, see `strip::scroll`.
    pub(super) fn scroll_list(&mut self, dy: f64) -> bool {
        if self.on_top() || self.drag.is_some_and(|d| d.active && d.item.is_tile()) {
            return false;
        }
        let space = self.browser.active_space().id();
        let max = self.list_max_scroll();
        if self.list_scroll.scroll_by(space, dy, max) {
            // Rows moved under a still pointer, so the old hover is wrong.
            if self.hover.take().is_some() {
                self.update_fills();
            }
            self.apply_sidebar_frames(&self.chrome_now());
        }
        true
    }

    /// Before a render: keeps each list's scroll in range, and scrolls a newly
    /// active tab into view. Sizes come from `chrome`, as the sidebar's views
    /// may not have their frames yet.
    pub(super) fn settle_list_scroll(&mut self, chrome: &ChromeLayout) {
        let spaces: Vec<_> = self.browser.spaces().iter().map(|s| s.id()).collect();
        self.list_scroll.retain(|id| spaces.contains(&id));
        if self.on_top() {
            self.settle_strip_scroll();
            return;
        }
        let (width, height) = (chrome.sidebar.width, chrome.sidebar.height);
        let space = self.browser.active_space();
        let id = space.id();
        let plain = layout::layout_space(space, self.browser.essentials(), width);
        let bottom = self.list_bottom(width, height);
        let max = plain.max_scroll(bottom);
        self.list_scroll.clamp(id, max);
        let active = space.active();
        if !self.list_scroll.note_active(active) {
            return;
        }
        // Only a row in the list scrolls into view. The rest hold still.
        let row = active.and_then(|t| {
            let n = plain
                .items
                .iter()
                .position(|(i, _)| *i == SidebarItem::Tab(t))?;
            let r = plain.items[n].1;
            (n >= plain.fixed).then_some((r.y, r.max_y() + tab_slope::RISE))
        });
        if let Some(row) = row {
            self.list_scroll
                .reveal(id, row, (plain.list_top, bottom), max);
        }
    }

    /// Scrolls the active space's list so `item`'s row shows, as the keyboard
    /// ring moves onto it. Rows above the list hold still and need nothing.
    pub(super) fn reveal_row(&mut self, item: SidebarItem) {
        if self.on_top() {
            self.reveal_in_strip(item);
            self.render(0.0);
            return;
        }
        let (width, height) = self.sidebar_size();
        let space = self.browser.active_space();
        let id = space.id();
        let plain = layout::layout_space(space, self.browser.essentials(), width);
        let bottom = self.list_bottom(width, height);
        let max = plain.max_scroll(bottom);
        let Some(n) = plain.items.iter().position(|(i, _)| *i == item) else {
            return;
        };
        if n < plain.fixed {
            return;
        }
        let r = plain.items[n].1;
        self.list_scroll.reveal(
            id,
            (r.y, r.max_y() + tab_slope::RISE),
            (plain.list_top, bottom),
            max,
        );
        self.render(0.0);
    }

    /// The scroll bar and the hairline over the list, for the active space's
    /// `layout` with its list ending at `bottom`. Hidden while spaces slide.
    pub(super) fn apply_list_scroller(
        &self,
        layout: &layout::SpaceLayout,
        width: f64,
        bottom: f64,
        swipe: f64,
    ) {
        let still = swipe == 0.0;
        let bar = layout.list_scroller(width, bottom).filter(|_| still);
        self.ui.list_scroller.setHidden(bar.is_none());
        if let Some(bar) = bar {
            self.ui.list_scroller.setFrame(ns_rect(bar));
        }
        let edge = layout.list_edge().filter(|_| still);
        self.ui.list_edge.setHidden(edge.is_none());
        if let Some(edge) = edge {
            self.ui.list_edge.setFrame(ns_rect(edge));
        }
    }
}
