//! Scrolling your tabs along the tab row once they run out of room. The offsets
//! are `model::sidebar_scroll`, as in the sidebar, and the geometry is
//! `model::layout::strip`.
//!
//! Over a crowded tab row a scroll either way moves the tabs. Over the toolbar
//! row, or while every tab fits, a sideways swipe changes space.

use super::*;

impl State {
    /// One space's tab row, not scrolled.
    pub(super) fn strip_row(&self, space: &Space, bar: &StripBar) -> SpaceLayout {
        layout::layout_strip(
            space,
            self.browser.essentials(),
            bar.tabs.width,
            bar.center,
            self.ui.strip.held.get(),
        )
    }

    /// Moves your tabs by a scroll over the tab row, whichever way the fingers
    /// went more. False when there is nothing to scroll there.
    pub(in crate::mac::controller) fn scroll_strip(&mut self, dx: f64, dy: f64) -> bool {
        if self.ui.strip.on_tools.get() {
            return false;
        }
        let bar = self.strip_bar();
        let space = self.browser.active_space();
        let id = space.id();
        let max = self.strip_row(space, &bar).strip_max_scroll();
        if max <= 0.0 {
            return false;
        }
        let delta = if dx.abs() > dy.abs() { dx } else { dy };
        if self.list_scroll.scroll_by(id, delta, max) {
            // Tabs moved under a still pointer, so the old hover is wrong.
            if self.hover.take().is_some() {
                self.update_fills();
            }
            self.apply_sidebar_frames(&self.chrome_now());
        }
        true
    }

    /// Before a render: keeps the scroll in range, and scrolls the active tab
    /// into view when it is newly active or the row's room changed, as a
    /// resized window does.
    pub(in crate::mac::controller) fn settle_strip_scroll(&mut self) {
        let bar = self.strip_bar();
        let space = self.browser.active_space();
        let (id, active) = (space.id(), space.active());
        let row = self.strip_row(space, &bar);
        self.list_scroll.clamp(id, row.strip_max_scroll());
        let view = row.strip_view();
        let resized = self.ui.strip.view.replace(view) != view;
        if (self.list_scroll.note_active(active) || resized)
            && let Some(tab) = active
        {
            self.reveal_in_strip(SidebarItem::Tab(tab));
        }
    }

    /// Scrolls just enough to show `item`. What holds still needs nothing.
    pub(in crate::mac::controller) fn reveal_in_strip(&mut self, item: SidebarItem) {
        let bar = self.strip_bar();
        let space = self.browser.active_space();
        let id = space.id();
        let row = self.strip_row(space, &bar);
        let (Some(rect), Some(view)) = (row.rect_of(item), row.strip_view()) else {
            return;
        };
        if !row.holds_still(item) {
            let max = row.strip_max_scroll();
            self.list_scroll
                .reveal(id, (rect.x, rect.max_x()), view, max);
        }
    }

    /// The hairlines where more tabs wait past the list's ends. Hidden while
    /// spaces slide.
    pub(super) fn apply_strip_edges(&self, row: &SpaceLayout, bar: &StripBar, swipe: f64) {
        let views = [&self.ui.list_edge, &self.ui.strip.end_edge];
        for (view, edge) in views.into_iter().zip(row.strip_edges()) {
            let edge = edge.filter(|_| swipe == 0.0);
            view.setHidden(edge.is_none());
            if let Some(edge) = edge {
                view.setFrame(ns_rect(edge.offset(bar.tabs.x, bar.tabs.y)));
            }
        }
    }
}
