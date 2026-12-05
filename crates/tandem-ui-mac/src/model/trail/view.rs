//! Whether the agent panel is open, which of the trail's lines are in view, and
//! the room they take.

use std::ops::Range;

use tandem_core::TabId;

use crate::tokens::trail;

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

    /// The lines in view, of `total`, in `room` points, when line `i` is
    /// `height(i)` points tall: the newest, less those scrolled back, then older
    /// ones while they fit, at most [`trail::MAX_ROWS`]. A line taller than the
    /// room still shows, alone.
    #[must_use]
    pub fn range(
        &self,
        total: usize,
        room: f64,
        mut height: impl FnMut(usize) -> f64,
    ) -> Range<usize> {
        let end = total - self.back.min(total);
        let mut start = end;
        let mut used = 0.0;
        while start > 0 && end - start < trail::MAX_ROWS {
            let h = height(start - 1);
            if start < end && used + h > room {
                break;
            }
            used += h;
            start -= 1;
        }
        start..end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line one row tall.
    fn rows(_: usize) -> f64 {
        trail::ROW
    }

    /// Room for `n` rows.
    fn room(n: usize) -> f64 {
        // Small test numbers, so the cast is exact.
        #[allow(clippy::cast_precision_loss)]
        let n = n as f64;
        n * trail::ROW
    }

    #[test]
    fn the_newest_lines_show_first_and_scroll_goes_back() {
        let mut view = TrailView::default();
        assert!(view.is_open());
        assert_eq!(view.range(30, room(14), rows), 16..30);
        assert_eq!(view.range(5, room(14), rows), 0..5);

        // Half a row does nothing yet. The rest of it moves one row.
        assert!(!view.scroll(trail::ROW / 2.0, 30, 14));
        assert!(view.scroll(trail::ROW / 2.0, 30, 14));
        assert_eq!(view.range(30, room(14), rows), 15..29);

        // Far past the top stops at the first line.
        view.scroll(trail::ROW * 100.0, 30, 14);
        assert_eq!(view.range(30, room(14), rows), 0..14);
        view.scroll(-trail::ROW * 100.0, 30, 14);
        assert_eq!(view.range(30, room(14), rows), 16..30);
    }

    #[test]
    fn another_tab_or_a_toggle_starts_at_the_newest() {
        let mut view = TrailView::default();
        let (a, b) = (TabId::new(), TabId::new());
        view.show_tab(a);
        view.scroll(trail::ROW * 3.0, 30, 14);
        view.show_tab(a);
        assert_eq!(view.range(30, room(14), rows), 13..27);
        view.show_tab(b);
        assert_eq!(view.range(30, room(14), rows), 16..30);
        view.scroll(trail::ROW * 3.0, 30, 14);
        view.toggle();
        assert!(!view.is_open());
        assert_eq!(view.range(30, room(14), rows), 16..30);
    }

    #[test]
    fn wrapped_lines_take_more_room() {
        let view = TrailView::default();
        // The newest line wraps onto three rows, so two fewer older ones show.
        let tall = |i: usize| if i == 29 { room(3) } else { trail::ROW };
        assert_eq!(view.range(30, room(14), tall), 18..30);
        // A line taller than the room still shows, alone.
        assert_eq!(view.range(30, room(2), tall), 29..30);
        assert_eq!(view.range(0, room(2), tall), 0..0);
        assert_eq!(view.range(30, 0.0, rows), 29..30);
    }

    #[test]
    fn rows_fit_the_cap() {
        let view = TrailView::default();
        assert_eq!(view.range(100, 10_000.0, rows).len(), trail::MAX_ROWS);
    }
}
