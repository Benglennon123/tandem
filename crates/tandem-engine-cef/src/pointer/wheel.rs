//! Wheel deltas for a scroll, and where the scroll ended as a percentage.
//!
//! A scroll is mouse wheel turns over a node's box, or over the page. Each turn moves
//! at most one viewport, so pages that load more on scroll, or unlock a button at the
//! end, see the scroll events they expect. A page is 90 percent of the visible
//! height, so one line stays in view between pages.

/// Where to scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ScrollTo {
    /// Down by some pages.
    #[default]
    Down,
    /// Up by some pages.
    Up,
    /// To the start.
    Top,
    /// To the end.
    Bottom,
    /// Until the node is in view. Done with `DOM.scrollIntoViewIfNeeded`, not the
    /// wheel.
    IntoView,
}

/// How far a box is scrolled, in CSS pixels, as `scrollTop`, `scrollHeight` and
/// `clientHeight` report it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ScrollMetrics {
    /// Distance scrolled from the top.
    pub top: f64,
    /// Height of all the content.
    pub height: f64,
    /// Height of the visible part.
    pub client: f64,
}

/// Share of the visible height one page scrolls.
const PAGE_SHARE: f64 = 0.9;

/// Most pages one scroll action moves.
pub(crate) const MAX_PAGES: u32 = 20;

impl ScrollMetrics {
    /// How far the box can scroll in all.
    pub(crate) fn range(self) -> f64 {
        (self.height - self.client).max(0.0)
    }

    /// Whether there is anything to scroll.
    pub(crate) fn scrollable(self) -> bool {
        self.range() >= 1.0
    }

    /// How far down the box is, from 0 to 100. A box that cannot scroll is at 100,
    /// since all of it is in view.
    pub(crate) fn percent(self) -> u8 {
        if !self.scrollable() {
            return 100;
        }
        let share = (self.top / self.range()).clamp(0.0, 1.0);
        // In range 0 to 100 after the clamp, so the cast cannot truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let percent = (share * 100.0).round() as u8;
        percent
    }
}

/// The total wheel movement for a scroll, in CSS pixels down. Negative is up. It never
/// goes past either end, so a scroll to the bottom stops at the bottom. `pages` is held
/// between 1 and [`MAX_PAGES`].
pub(crate) fn delta(to: ScrollTo, pages: u32, m: ScrollMetrics) -> f64 {
    let page = m.client * PAGE_SHARE;
    let pages = f64::from(pages.clamp(1, MAX_PAGES));
    let wanted = match to {
        ScrollTo::Down => page * pages,
        ScrollTo::Up => -page * pages,
        ScrollTo::Top => -m.top,
        ScrollTo::Bottom => m.range() - m.top,
        ScrollTo::IntoView => 0.0,
    };
    wanted.clamp(-m.top, (m.range() - m.top).max(0.0))
}

/// Smallest wheel turn when a box reports almost no visible height.
const MIN_TURN: f64 = 100.0;

/// Splits a movement into wheel turns of at most one visible height each.
pub(crate) fn turns(delta: f64, client: f64) -> Vec<f64> {
    let step = client.max(MIN_TURN);
    let mut left = delta;
    let mut out = Vec::new();
    while left.abs() >= 1.0 {
        let turn = left.clamp(-step, step);
        out.push(turn);
        left -= turn;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MID: ScrollMetrics = ScrollMetrics {
        top: 500.0,
        height: 3000.0,
        client: 1000.0,
    };

    #[test]
    fn a_page_down_is_most_of_the_view() {
        assert_eq!(delta(ScrollTo::Down, 1, MID), 900.0);
        assert_eq!(delta(ScrollTo::Up, 1, MID), -500.0);
    }

    #[test]
    fn pages_add_up_but_stop_at_the_end() {
        let top = ScrollMetrics { top: 0.0, ..MID };
        assert_eq!(delta(ScrollTo::Down, 2, top), 1800.0);
        assert_eq!(delta(ScrollTo::Down, 5, top), 2000.0);
        assert_eq!(delta(ScrollTo::Down, 0, top), 900.0);
    }

    #[test]
    fn top_and_bottom_go_to_the_ends() {
        assert_eq!(delta(ScrollTo::Top, 1, MID), -500.0);
        assert_eq!(delta(ScrollTo::Bottom, 1, MID), 1500.0);
        assert_eq!(delta(ScrollTo::IntoView, 1, MID), 0.0);
    }

    #[test]
    fn a_box_that_cannot_scroll_does_not_move() {
        let fits = ScrollMetrics {
            top: 0.0,
            height: 400.0,
            client: 600.0,
        };
        assert_eq!(delta(ScrollTo::Down, 3, fits), 0.0);
        assert_eq!(delta(ScrollTo::Bottom, 1, fits), 0.0);
        assert!(!fits.scrollable());
        assert_eq!(fits.percent(), 100);
    }

    #[test]
    fn percent_is_share_of_the_range() {
        assert_eq!(MID.percent(), 25);
        assert_eq!(ScrollMetrics { top: 0.0, ..MID }.percent(), 0);
        assert_eq!(ScrollMetrics { top: 2000.0, ..MID }.percent(), 100);
        assert_eq!(ScrollMetrics { top: 2600.0, ..MID }.percent(), 100);
    }

    #[test]
    fn long_moves_split_into_turns_of_one_view() {
        assert_eq!(turns(2500.0, 1000.0), [1000.0, 1000.0, 500.0]);
        assert_eq!(turns(-1200.0, 1000.0), [-1000.0, -200.0]);
        assert!(turns(0.4, 1000.0).is_empty());
        assert_eq!(turns(250.0, 0.0), [100.0, 100.0, 50.0]);
    }
}
