//! Wheel deltas for a scroll, and where the scroll ended as a percentage.
//!
//! A scroll is mouse wheel turns over a node's box, or over the page, one at a time.
//! Each turn moves at most one viewport, so pages that load more on scroll, or unlock a
//! button at the end, see the scroll events they expect. A page is 90 percent of the visible
//! height, so one line stays in view between pages. A `percent` scroll jumps instead, and
//! `top` or `bottom` jumps the rest of the way when the turns run out.

use serde_json::Value;
use tandem_core::action::{Percent, ScrollTo};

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
    /// Whether the page is hidden, as in a covered window. A hidden page draws no
    /// frames, and Chromium holds wheel input until the next frame.
    pub hidden: bool,
}

/// Share of the visible height one page scrolls.
const PAGE_SHARE: f64 = 0.9;

/// Most pages one scroll action moves.
pub(crate) const MAX_PAGES: u32 = 20;

impl ScrollMetrics {
    /// Reads `[top, height, client, hidden]`, as the scroller script returns it. A
    /// missing `hidden` reads as visible.
    pub(crate) fn from_value(value: &Value) -> Option<ScrollMetrics> {
        let n = |i: usize| value.get(i)?.as_f64().filter(|v| v.is_finite());
        Some(ScrollMetrics {
            top: n(0)?,
            height: n(1)?,
            client: n(2)?,
            hidden: value.get(3).and_then(Value::as_bool).unwrap_or(false),
        })
    }

    /// How far the box can scroll in all.
    pub(crate) fn range(self) -> f64 {
        (self.height - self.client).max(0.0)
    }

    /// Whether there is anything to scroll.
    pub(crate) fn scrollable(self) -> bool {
        self.range() >= 1.0
    }

    /// How far down the box is, from 0 to 100, to two decimals. On a long list a
    /// whole percent is many rows, and the fraction lets the next jump land between.
    /// A box that cannot scroll is at 100, since all of it is in view.
    pub(crate) fn percent(self) -> f64 {
        if !self.scrollable() {
            return 100.0;
        }
        let share = (self.top / self.range()).clamp(0.0, 1.0);
        (share * 10_000.0).round() / 100.0
    }
}

/// Whether a scroll from `start` to `after` reached the end where a feed loads more,
/// so a late change is likely. A box already at its end that did not move fires no
/// scroll event, so nothing loads late. The scroll that reached the end waited already.
pub(crate) fn reached_end(to: ScrollTo, start: ScrollMetrics, after: ScrollMetrics) -> bool {
    let moved = (after.top - start.top).abs() >= 1.0;
    at_end(to, after) && (moved || after.range() < 1.0)
}

/// Whether a scroll ended where a feed loads more: at the bottom of its box, on a
/// scroll down, to the bottom, or to a percent. A box that cannot scroll counts, since
/// its first rows may not have come yet.
pub(crate) fn at_end(to: ScrollTo, m: ScrollMetrics) -> bool {
    matches!(to, ScrollTo::Down | ScrollTo::Bottom | ScrollTo::Percent) && m.top + 1.0 >= m.range()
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
        ScrollTo::IntoView | ScrollTo::Percent => 0.0,
    };
    wanted.clamp(-m.top, (m.range() - m.top).max(0.0))
}

/// Smallest wheel turn when a box reports almost no visible height.
const MIN_TURN: f64 = 100.0;

/// How many wheel turns a scroll may take. A page is one turn. `top` and `bottom` take
/// as many as they need, up to [`MAX_PAGES`].
pub(crate) fn turn_count(to: ScrollTo, pages: Option<u32>) -> u32 {
    match to {
        ScrollTo::Down | ScrollTo::Up => pages.unwrap_or(1).clamp(1, MAX_PAGES),
        ScrollTo::Top | ScrollTo::Bottom => MAX_PAGES,
        ScrollTo::IntoView | ScrollTo::Percent => 0,
    }
}

/// The note a scroll ends with: how far down it is, or why nothing moved. A page that
/// does not scroll usually holds its list in a box of its own, so the note says to pass
/// that box.
pub(crate) fn place_note(m: ScrollMetrics, page: bool) -> String {
    if m.scrollable() {
        format!("scrolled to {}%", m.percent())
    } else if page {
        "the page does not scroll. To scroll a list or box inside it, pass its ref".to_owned()
    } else {
        "nothing to scroll here".to_owned()
    }
}

/// Where `top` and `bottom` jump once their wheel turns run out short of the end, as
/// on a list longer than [`MAX_PAGES`] views. `None` when the box is at that end, or
/// for any other scroll.
pub(crate) fn rest_of_the_way(to: ScrollTo, m: ScrollMetrics) -> Option<f64> {
    let end = match to {
        ScrollTo::Top => 0.0,
        ScrollTo::Bottom => m.range(),
        _ => return None,
    };
    ((end - m.top).abs() >= 1.0).then_some(end)
}

/// The `scrollTop` that is `percent` of the way down the box. A jump sets it in one
/// go, so a long or virtual list needs no wheel turn per page.
pub(crate) fn percent_top(percent: Percent, m: ScrollMetrics) -> f64 {
    m.range() * percent.get() / 100.0
}

/// The next wheel turn, in CSS pixels down, from where the box is now: one page, or
/// at most one visible height towards an end. `None` once there is nowhere to go.
/// Read the box again after each turn, since pages that load more on scroll grow.
pub(crate) fn next_turn(to: ScrollTo, m: ScrollMetrics) -> Option<f64> {
    let step = m.client.max(MIN_TURN);
    let turn = delta(to, 1, m).clamp(-step, step);
    (turn.abs() >= 1.0).then_some(turn)
}

/// One step of a scroll.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    /// A wheel turn of this many CSS pixels down.
    Wheel(f64),
    /// Set `scrollTop` to this, on a hidden page, where a wheel turn would wait for a
    /// frame that never comes. The scroller script fires the scroll event itself.
    Set(f64),
}

/// The next step from where the box is now, as far as [`next_turn`] goes: a wheel
/// turn on a page that draws, or the same distance set directly on a hidden one.
pub(crate) fn next_step(to: ScrollTo, m: ScrollMetrics) -> Option<Step> {
    let turn = next_turn(to, m)?;
    Some(if m.hidden {
        Step::Set(m.top + turn)
    } else {
        Step::Wheel(turn)
    })
}

/// Whether a wheel turn of `turn` pixels from `before` has landed in full at `now`.
/// Most turns land in one frame, so the scroll moves on at once instead of waiting
/// to see the box hold still.
pub(crate) fn landed(before: ScrollMetrics, turn: f64, now: ScrollMetrics) -> bool {
    (now.top - (before.top + turn)).abs() < 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const MID: ScrollMetrics = ScrollMetrics {
        top: 500.0,
        height: 3000.0,
        client: 1000.0,
        hidden: false,
    };

    #[test]
    fn a_scroll_that_reaches_the_bottom_waits_for_more() {
        let end = ScrollMetrics { top: 2000.0, ..MID };
        assert!(at_end(ScrollTo::Bottom, end));
        assert!(at_end(ScrollTo::Down, end));
        assert!(at_end(ScrollTo::Percent, end));
        assert!(!at_end(ScrollTo::Up, end));
        assert!(!at_end(ScrollTo::Down, MID));
        let short = ScrollMetrics {
            top: 0.0,
            height: 400.0,
            ..MID
        };
        assert!(
            at_end(ScrollTo::Bottom, short),
            "a box that cannot scroll yet"
        );
    }

    #[test]
    fn a_scroll_already_at_the_end_expects_nothing_late() {
        let end = ScrollMetrics { top: 2000.0, ..MID };
        assert!(reached_end(ScrollTo::Bottom, MID, end));
        assert!(!reached_end(ScrollTo::Bottom, end, end));
        assert!(!reached_end(ScrollTo::Down, MID, MID));
        let short = ScrollMetrics {
            top: 0.0,
            height: 400.0,
            ..MID
        };
        assert!(
            reached_end(ScrollTo::Down, short, short),
            "a box that cannot scroll yet"
        );
    }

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
            hidden: false,
        };
        assert_eq!(delta(ScrollTo::Down, 3, fits), 0.0);
        assert_eq!(delta(ScrollTo::Bottom, 1, fits), 0.0);
        assert!(!fits.scrollable());
        assert_eq!(fits.percent(), 100.0);
    }

    #[test]
    fn percent_is_share_of_the_range() {
        assert_eq!(MID.percent(), 25.0);
        assert_eq!(ScrollMetrics { top: 0.0, ..MID }.percent(), 0.0);
        assert_eq!(ScrollMetrics { top: 2000.0, ..MID }.percent(), 100.0);
        assert_eq!(ScrollMetrics { top: 2600.0, ..MID }.percent(), 100.0);
        assert_eq!(ScrollMetrics { top: 1488.2, ..MID }.percent(), 74.41);
        assert_eq!(place_note(MID, true), "scrolled to 25%");
        let part = ScrollMetrics { top: 1488.2, ..MID };
        assert_eq!(place_note(part, true), "scrolled to 74.41%");
    }

    #[test]
    fn metrics_read_from_the_script_result() {
        let m = ScrollMetrics::from_value(&serde_json::json!([500, 3000.0, 1000]));
        assert_eq!(m, Some(MID));
        let hidden = ScrollMetrics::from_value(&serde_json::json!([500, 3000, 1000, true]));
        assert_eq!(
            hidden,
            Some(ScrollMetrics {
                hidden: true,
                ..MID
            })
        );
        assert_eq!(ScrollMetrics::from_value(&serde_json::json!([1, 2])), None);
        assert_eq!(ScrollMetrics::from_value(&serde_json::json!(null)), None);
    }

    #[test]
    fn turns_go_one_view_at_a_time_until_the_end() {
        assert_eq!(next_turn(ScrollTo::Bottom, MID), Some(1000.0));
        assert_eq!(next_turn(ScrollTo::Down, MID), Some(900.0));
        assert_eq!(next_turn(ScrollTo::Top, MID), Some(-500.0));
        let end = ScrollMetrics { top: 2000.0, ..MID };
        assert_eq!(next_turn(ScrollTo::Bottom, end), None);
        assert_eq!(next_turn(ScrollTo::IntoView, MID), None);
        let tiny = ScrollMetrics {
            top: 0.0,
            height: 900.0,
            client: 0.0,
            hidden: false,
        };
        assert_eq!(next_turn(ScrollTo::Bottom, tiny), Some(100.0));
    }

    #[test]
    fn pages_count_turns_and_ends_get_as_many_as_they_need() {
        assert_eq!(turn_count(ScrollTo::Down, None), 1);
        assert_eq!(turn_count(ScrollTo::Up, Some(3)), 3);
        assert_eq!(turn_count(ScrollTo::Down, Some(99)), MAX_PAGES);
        assert_eq!(turn_count(ScrollTo::Bottom, Some(1)), MAX_PAGES);
        assert_eq!(turn_count(ScrollTo::IntoView, None), 0);
        assert_eq!(turn_count(ScrollTo::Percent, Some(5)), 0);
    }

    #[test]
    fn the_note_says_where_it_is_or_what_to_scroll_instead() {
        assert_eq!(place_note(MID, true), "scrolled to 25%");
        let fits = ScrollMetrics {
            top: 0.0,
            height: 400.0,
            client: 600.0,
            hidden: false,
        };
        assert!(place_note(fits, true).contains("pass its ref"));
        assert_eq!(place_note(fits, false), "nothing to scroll here");
    }

    #[test]
    fn top_and_bottom_finish_what_the_turns_left() {
        assert_eq!(rest_of_the_way(ScrollTo::Bottom, MID), Some(2000.0));
        assert_eq!(rest_of_the_way(ScrollTo::Top, MID), Some(0.0));
        let end = ScrollMetrics { top: 2000.0, ..MID };
        assert_eq!(rest_of_the_way(ScrollTo::Bottom, end), None);
        assert_eq!(rest_of_the_way(ScrollTo::Down, MID), None);
    }

    #[test]
    fn a_percent_is_a_share_of_the_range_and_reads_back_the_same() {
        let p = |v: f64| Percent::new(v).unwrap();
        assert_eq!(percent_top(p(0.0), MID), 0.0);
        assert_eq!(percent_top(p(50.0), MID), 1000.0);
        assert_eq!(percent_top(p(200.0), MID), 2000.0);
        let at = ScrollMetrics {
            top: percent_top(p(74.41), MID),
            ..MID
        };
        assert_eq!(at.percent(), 74.41);
    }

    #[test]
    fn a_turn_has_landed_once_the_box_reaches_it() {
        let after = |top| ScrollMetrics { top, ..MID };
        assert!(landed(MID, 900.0, after(1400.0)));
        assert!(landed(MID, -500.0, after(0.5)));
        assert!(!landed(MID, 900.0, after(500.0)));
        assert!(!landed(MID, 900.0, after(1100.0)));
    }

    #[test]
    fn a_hidden_page_sets_the_box_instead_of_turning_the_wheel() {
        assert_eq!(next_step(ScrollTo::Down, MID), Some(Step::Wheel(900.0)));
        let hidden = ScrollMetrics {
            hidden: true,
            ..MID
        };
        assert_eq!(next_step(ScrollTo::Down, hidden), Some(Step::Set(1400.0)));
        assert_eq!(next_step(ScrollTo::Top, hidden), Some(Step::Set(0.0)));
        let end = ScrollMetrics {
            top: 2000.0,
            ..hidden
        };
        assert_eq!(next_step(ScrollTo::Bottom, end), None);
    }
}
