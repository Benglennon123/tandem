//! Whether the trail card shows, which of its lines are in view, and its height.

use std::ops::Range;

use tandem_core::TabId;

use crate::tokens::{space, trail};

/// The trail card's state in one window: open or closed, and how far back the
/// human scrolled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailView {
    open: bool,
    /// The tab whose trail shows. Another tab starts at the newest step.
    tab: Option<TabId>,
    /// Rows scrolled back from the newest.
    back: usize,
    /// Scroll that has not made a whole row yet.
    pending: f64,
}

impl Default for TrailView {
    fn default() -> Self {
        Self {
            open: true,
            tab: None,
            back: 0,
            pending: 0.0,
        }
    }
}

impl TrailView {
    /// True while the card shows on agent tabs.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the card, for every agent tab.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.back = 0;
        self.pending = 0.0;
    }

    /// Notes the tab the card shows. A new tab starts at its newest step.
    pub fn show_tab(&mut self, tab: TabId) {
        if self.tab != Some(tab) {
            self.tab = Some(tab);
            self.back = 0;
            self.pending = 0.0;
        }
    }

    /// Scrolls by `dy` points, as AppKit reports it: up the list, to older steps,
    /// when positive. `total` lines, `fits` in view. Returns true if the view moved.
    pub fn scroll(&mut self, dy: f64, total: usize, fits: usize) -> bool {
        let max = total.saturating_sub(fits);
        self.pending += dy;
        let before = self.back;
        while self.pending >= trail::ROW {
            self.pending -= trail::ROW;
            self.back = (self.back + 1).min(max);
        }
        while self.pending <= -trail::ROW {
            self.pending += trail::ROW;
            self.back = self.back.saturating_sub(1);
        }
        // At an end, scroll past it does not build up.
        if (self.back == 0 && self.pending < 0.0) || (self.back == max && self.pending > 0.0) {
            self.pending = 0.0;
        }
        self.back != before
    }

    /// The lines in view, of `total`, with `fits` rows of room.
    #[must_use]
    pub fn range(&self, total: usize, fits: usize) -> Range<usize> {
        let shown = total.min(fits);
        let back = self.back.min(total - shown);
        let end = total - back;
        end - shown..end
    }
}

/// How many rows fit in `height` points, at most [`trail::MAX_ROWS`].
#[must_use]
pub fn rows_that_fit(height: f64) -> usize {
    let room = ((height - trail::HEADER - space::S8) / trail::ROW).floor();
    if room <= 0.0 {
        return 0;
    }
    // Bounded by the check above and the cap below.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = room as usize;
    rows.min(trail::MAX_ROWS)
}

/// The card's height for `rows` rows: the header, the rows, and a little room under.
#[must_use]
pub fn card_height(rows: usize) -> f64 {
    // A handful of rows, so the cast is exact.
    #[allow(clippy::cast_precision_loss)]
    let rows = rows as f64;
    trail::HEADER + rows * trail::ROW + space::S8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_lines_show_first_and_scroll_goes_back() {
        let mut view = TrailView::default();
        assert!(view.is_open());
        assert_eq!(view.range(30, 14), 16..30);
        assert_eq!(view.range(5, 14), 0..5);

        // Half a row does nothing yet. The rest of it moves one row.
        assert!(!view.scroll(trail::ROW / 2.0, 30, 14));
        assert!(view.scroll(trail::ROW / 2.0, 30, 14));
        assert_eq!(view.range(30, 14), 15..29);

        // Far past the top stops at the first line.
        view.scroll(trail::ROW * 100.0, 30, 14);
        assert_eq!(view.range(30, 14), 0..14);
        view.scroll(-trail::ROW * 100.0, 30, 14);
        assert_eq!(view.range(30, 14), 16..30);
    }

    #[test]
    fn another_tab_or_a_toggle_starts_at_the_newest() {
        let mut view = TrailView::default();
        let (a, b) = (TabId::new(), TabId::new());
        view.show_tab(a);
        view.scroll(trail::ROW * 3.0, 30, 14);
        view.show_tab(a);
        assert_eq!(view.range(30, 14), 13..27);
        view.show_tab(b);
        assert_eq!(view.range(30, 14), 16..30);
        view.scroll(trail::ROW * 3.0, 30, 14);
        view.toggle();
        assert!(!view.is_open());
        assert_eq!(view.range(30, 14), 16..30);
    }

    #[test]
    fn rows_fit_the_room_and_the_cap() {
        assert_eq!(rows_that_fit(0.0), 0);
        assert_eq!(rows_that_fit(card_height(3)), 3);
        assert_eq!(rows_that_fit(10_000.0), trail::MAX_ROWS);
    }
}
