//! The Downloads card: a `paper` card with the one shadow, a sidebar wide. In
//! the sidebar it pops up above the downloads button in the bottom bar, inset
//! from the sidebar's edge. With the tabs on top it hangs under the downloads
//! button, its right edge in line with the button's. It shows while it is open
//! and the sidebar shows.

use super::super::*;
use crate::model::downloads::list::downloads_height;
use crate::model::sidebar::DEFAULT_WIDTH;

/// Room between the card and the window's edge.
const EDGE_GAP: f64 = layout::CONTENT_INSET;

impl State {
    /// Places the card by its button, or hides it.
    pub(in crate::mac::controller) fn apply_downloads_card(&self, chrome: &ChromeLayout) {
        let card = &self.ui.downloads_card;
        let d = &self.downloads;
        let frame = if d.is_open() && self.sidebar.is_visible() {
            self.downloads_card_frame(chrome)
        } else {
            None
        };
        let Some(frame) = frame else {
            card.setHidden(true);
            return;
        };
        card.setFrame(ns_rect(frame));
        card.setHidden(false);
        d.list
            .layout_inside(&d.model, (frame.width, frame.height), d.card.scroll());
    }

    /// Where the card goes in the window, or `None` when its button is not
    /// there to hang it from.
    fn downloads_card_frame(&self, chrome: &ChromeLayout) -> Option<Rect> {
        let sb = chrome.sidebar;
        let window = self.ui.root.bounds().size;
        let width = DEFAULT_WIDTH.min(window.width - 2.0 * EDGE_GAP).max(0.0);
        let model = &self.downloads.model;
        if self.on_top() {
            let button = self.strip_bar().downloads?;
            let top = sb.max_y() + space::S4;
            let height = downloads_height(model, width, window.height - top);
            // Under the button, its right edge in line with the button's.
            let right = (sb.x + button.max_x()).min(sb.max_x() - EDGE_GAP);
            return Some(Rect::new(right - width, top, width, height));
        }
        // Above the button, inside the sidebar's edges, so it never runs into
        // the page's sheet.
        let button = layout::downloads_button(sb.height);
        let bottom = sb.y + button.y - space::S4;
        let width = (sb.width - 2.0 * space::S8).max(0.0);
        let height = downloads_height(model, width, bottom - sb.y);
        Some(Rect::new(sb.x + space::S8, bottom - height, width, height))
    }
}
