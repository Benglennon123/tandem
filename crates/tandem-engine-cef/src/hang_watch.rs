//! Plain logic behind the hang watch: is a visible page's renderer still answering?
//!
//! While a page is on screen, the browser pings its renderer every [`TICK`]. The
//! renderer answers on its main thread, the one that runs the page's scripts, so a
//! page stuck in a script stops answering. Once the unanswered ping is older than
//! [`BUDGET`] the page counts as hung. Its next answer counts as recovered.
//!
//! No CEF types, so it is tested in every build. `embed::hang` drives it.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::time::{Duration, Instant};

/// How often a visible page is pinged.
pub(crate) const TICK: Duration = Duration::from_secs(1);

/// How often the watch looks again while pages count as visible but no window of
/// theirs is on screen: minimized, covered, or on a sleeping display. Nothing is
/// pinged then, so the renderers sleep, and a window coming back is seen within
/// this.
pub(crate) const OFF_SCREEN_TICK: Duration = Duration::from_secs(5);

/// How long a visible page's renderer may go without answering before the page
/// counts as hung. Long enough that a heavy page finishing a load is not caught.
pub(crate) const BUDGET: Duration = Duration::from_secs(8);

/// One page's watch.
#[derive(Debug, Default)]
pub(crate) struct HangWatch {
    /// A document has committed, so a live renderer can answer. False before the
    /// first commit and after the process ends.
    armed: bool,
    /// The page is on screen. Hidden renderers run at low priority, so they are
    /// not watched.
    visible: bool,
    /// The number the next ping carries.
    next: i32,
    /// The ping waiting for an answer, and when the clock for it started.
    waiting: Option<(i32, Instant)>,
    /// The page counts as hung now.
    hung: bool,
}

/// What a tick asks the caller to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Nothing.
    Idle,
    /// Send a ping with this number.
    Ping(i32),
    /// The page just became hung, after waiting this long.
    Hung(Duration),
}

/// What an answer from the renderer means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Not the ping we wait for. A ping from before the page was hidden or replaced.
    Stale,
    /// The page is fine.
    InTime,
    /// The page was hung and answers again, after this long.
    Recovered(Duration),
}

impl HangWatch {
    /// A new document committed in the main frame. Pings sent to the one before
    /// may never come back, so they are forgotten.
    pub(crate) fn committed(&mut self) {
        self.armed = true;
        self.waiting = None;
        self.hung = false;
    }

    /// The renderer process ended. Nothing answers until the next commit.
    pub(crate) fn ended(&mut self) {
        self.armed = false;
        self.waiting = None;
        self.hung = false;
    }

    /// The page came on screen or left it.
    pub(crate) fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        if !visible {
            self.waiting = None;
        }
    }

    /// Whether the page needs ticks: it has a document and is the visible tab.
    pub(crate) fn wants_ticks(&self) -> bool {
        self.armed && self.visible
    }

    /// Runs once per [`TICK`]. `held` is true while something outside the page
    /// holds its renderer on purpose, such as a JavaScript dialog or a DevTools
    /// breakpoint. That time does not count.
    pub(crate) fn tick(&mut self, now: Instant, held: bool) -> Step {
        if !self.armed || !self.visible {
            return Step::Idle;
        }
        if held {
            if let Some((_, since)) = &mut self.waiting {
                *since = now;
            }
            return Step::Idle;
        }
        match self.waiting {
            None => {
                let seq = self.next;
                self.next = self.next.wrapping_add(1);
                self.waiting = Some((seq, now));
                Step::Ping(seq)
            }
            Some((_, since)) if !self.hung && now.duration_since(since) >= BUDGET => {
                self.hung = true;
                Step::Hung(now.duration_since(since))
            }
            Some(_) => Step::Idle,
        }
    }

    /// The renderer answered ping `seq`.
    pub(crate) fn answer(&mut self, seq: i32, now: Instant) -> Answer {
        let Some((waiting, since)) = self.waiting else {
            return Answer::Stale;
        };
        if waiting != seq {
            return Answer::Stale;
        }
        self.waiting = None;
        if std::mem::take(&mut self.hung) {
            Answer::Recovered(now.duration_since(since))
        } else {
            Answer::InTime
        }
    }

    /// Chromium's own hang monitor found the page hung. Returns true if it was not
    /// hung already.
    pub(crate) fn mark_hung(&mut self) -> bool {
        !std::mem::replace(&mut self.hung, true)
    }

    /// Chromium saw the renderer answer again. Returns true if it was hung.
    pub(crate) fn mark_responsive(&mut self) -> bool {
        self.waiting = None;
        std::mem::take(&mut self.hung)
    }

    /// The human chose to wait. The page gets another full budget.
    pub(crate) fn wait_more(&mut self, now: Instant) {
        self.hung = false;
        if let Some((_, since)) = &mut self.waiting {
            *since = now;
        }
    }

    /// True while the page counts as hung.
    #[cfg(test)]
    pub(crate) fn is_hung(&self) -> bool {
        self.hung
    }
}

/// How long until the next tick, given how many pages want ticks and how many of
/// those are on screen. `None` stops the ticker until a page wants ticks again, so
/// a tandem with nothing to watch never wakes for it.
pub(crate) fn cadence(watching: usize, on_screen: usize) -> Option<Duration> {
    if watching == 0 {
        None
    } else if on_screen == 0 {
        Some(OFF_SCREEN_TICK)
    } else {
        Some(TICK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ticker_stops_with_nothing_to_watch_and_slows_off_screen() {
        assert_eq!(cadence(0, 0), None);
        assert_eq!(cadence(3, 0), Some(OFF_SCREEN_TICK));
        assert_eq!(cadence(3, 1), Some(TICK));
    }

    #[test]
    fn the_ticker_never_wakes_more_than_once_a_second() {
        // Energy guard: each tick wakes the browser and pings a renderer.
        assert!(TICK >= Duration::from_secs(1));
        assert!(OFF_SCREEN_TICK >= Duration::from_secs(5));
        assert!(BUDGET > OFF_SCREEN_TICK);
    }

    #[test]
    fn only_armed_visible_pages_want_ticks() {
        let mut w = HangWatch::default();
        assert!(!w.wants_ticks());
        w.committed();
        assert!(!w.wants_ticks());
        w.set_visible(true);
        assert!(w.wants_ticks());
        w.ended();
        assert!(!w.wants_ticks());
    }

    fn watched(now: Instant) -> HangWatch {
        let mut w = HangWatch::default();
        w.committed();
        w.set_visible(true);
        assert_eq!(w.tick(now, false), Step::Ping(0));
        w
    }

    #[test]
    fn a_page_that_answers_is_never_hung() {
        let t = Instant::now();
        let mut w = watched(t);
        assert_eq!(w.answer(0, t + TICK / 2), Answer::InTime);
        assert_eq!(w.tick(t + TICK, false), Step::Ping(1));
        assert_eq!(w.answer(1, t + TICK), Answer::InTime);
        assert!(!w.is_hung());
    }

    #[test]
    fn silence_past_the_budget_is_a_hang_reported_once() {
        let t = Instant::now();
        let mut w = watched(t);
        assert_eq!(w.tick(t + BUDGET / 2, false), Step::Idle);
        assert_eq!(w.tick(t + BUDGET, false), Step::Hung(BUDGET));
        assert_eq!(w.tick(t + BUDGET * 2, false), Step::Idle);
        assert!(w.is_hung());
    }

    #[test]
    fn a_late_answer_is_a_recovery() {
        let t = Instant::now();
        let mut w = watched(t);
        w.tick(t + BUDGET, false);
        let late = t + BUDGET + TICK;
        assert_eq!(w.answer(0, late), Answer::Recovered(BUDGET + TICK));
        assert!(!w.is_hung());
        assert_eq!(w.tick(late, false), Step::Ping(1));
    }

    #[test]
    fn hidden_and_uncommitted_pages_are_not_pinged() {
        let t = Instant::now();
        let mut fresh = HangWatch::default();
        fresh.set_visible(true);
        assert_eq!(fresh.tick(t, false), Step::Idle);

        let mut w = watched(t);
        w.set_visible(false);
        assert_eq!(w.tick(t + BUDGET * 2, false), Step::Idle);
        assert_eq!(w.answer(0, t), Answer::Stale);
    }

    #[test]
    fn an_ended_process_is_not_a_hang() {
        let t = Instant::now();
        let mut w = watched(t);
        w.ended();
        assert_eq!(w.tick(t + BUDGET * 2, false), Step::Idle);
        w.committed();
        assert_eq!(w.tick(t + BUDGET * 2, false), Step::Ping(1));
    }

    #[test]
    fn a_dialog_or_breakpoint_stops_the_clock() {
        let t = Instant::now();
        let mut w = watched(t);
        assert_eq!(w.tick(t + BUDGET * 3, true), Step::Idle);
        assert_eq!(w.tick(t + BUDGET * 3 + TICK, false), Step::Idle);
        assert_eq!(w.tick(t + BUDGET * 4, false), Step::Hung(BUDGET));
    }

    #[test]
    fn waiting_gives_a_full_budget_again() {
        let t = Instant::now();
        let mut w = watched(t);
        w.tick(t + BUDGET, false);
        w.wait_more(t + BUDGET);
        assert!(!w.is_hung());
        assert_eq!(w.tick(t + BUDGET + BUDGET / 2, false), Step::Idle);
        assert_eq!(w.tick(t + BUDGET * 2, false), Step::Hung(BUDGET));
    }

    #[test]
    fn chromium_and_the_watch_agree_on_one_hang() {
        let t = Instant::now();
        let mut w = watched(t);
        assert!(w.mark_hung());
        assert!(!w.mark_hung());
        assert_eq!(w.tick(t + BUDGET, false), Step::Idle);
        assert!(w.mark_responsive());
        assert!(!w.mark_responsive());
    }

    #[test]
    fn a_new_document_forgets_old_pings() {
        let t = Instant::now();
        let mut w = watched(t);
        w.committed();
        assert_eq!(w.answer(0, t), Answer::Stale);
        assert_eq!(w.tick(t, false), Step::Ping(1));
    }
}
