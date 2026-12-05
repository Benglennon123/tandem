//! Back and forward steps, and whether Chromium's back/forward cache served them.
//!
//! tandem keeps two pages per tab in the back/forward cache (`switches.rs`). A step
//! back to one of them is instant. A step further back loads the page again. This
//! tells the two apart, so the app can count what the smaller cache costs.
//!
//! A step starts when the app asks to go back or forward. A page loaded again asks
//! the network, or the HTTP cache, so Chromium asks `on_before_browse` with the
//! back or forward qualifier first. A page restored from the back/forward cache
//! makes no request and commits at once. So a step that commits without a request
//! was cached, and one that made a request was not.
//!
//! No CEF types, so it is tested in every build. `embed::load` drives it.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::time::{Duration, Instant};

/// Chromium's transition qualifier for a back or forward navigation,
/// `TT_FORWARD_BACK_FLAG`.
pub(crate) const FORWARD_BACK: u32 = 0x0100_0000;

/// A step that has not committed after this long is dropped, such as one the page
/// cancelled.
const GIVE_UP: Duration = Duration::from_secs(60);

/// One back or forward step, once it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryStep {
    /// The page came from the back/forward cache, so it showed at once.
    pub cached: bool,
    /// From asking to the page committing: when the human first saw it.
    pub commit: Duration,
    /// From asking to the load ending. The same as `commit` for a cached page.
    pub done: Duration,
}

/// One browser's step in progress.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Steps {
    /// When the step was asked for, if one is running.
    asked: Option<Instant>,
    /// The step made a request: the page is loading again.
    loading: bool,
    /// How long after asking the page committed, for a step that loads again.
    commit: Option<Duration>,
}

impl Steps {
    /// The app asked to go back or forward at `at`.
    pub(crate) fn asked(&mut self, at: Instant) {
        *self = Self {
            asked: Some(at),
            ..Self::default()
        };
    }

    /// A main frame request went out with `transition`. A back or forward one
    /// means the step loads its page again. One the app did not ask for, such as
    /// `history.back()` from the page, starts its step here.
    pub(crate) fn requested(&mut self, transition: u32, at: Instant) {
        if transition & FORWARD_BACK == 0 {
            // Another navigation took over.
            *self = Self::default();
            return;
        }
        if self.asked.is_none() {
            self.asked = Some(at);
        }
        self.loading = true;
    }

    /// The main frame committed a new document at `at`. A step that made no
    /// request was cached, and is done now.
    pub(crate) fn committed(&mut self, at: Instant) -> Option<HistoryStep> {
        let asked = self.asked?;
        let since = at.saturating_duration_since(asked);
        if since > GIVE_UP {
            *self = Self::default();
            return None;
        }
        if self.loading {
            self.commit.get_or_insert(since);
            return None;
        }
        *self = Self::default();
        Some(HistoryStep {
            cached: true,
            commit: since,
            done: since,
        })
    }

    /// Loading stopped at `at`. A step that loaded its page again is done now, if it
    /// committed.
    pub(crate) fn ended(&mut self, at: Instant) -> Option<HistoryStep> {
        let asked = self.asked?;
        if !self.loading {
            // A cached step that has not committed yet keeps waiting.
            return None;
        }
        let commit = self.commit;
        *self = Self::default();
        Some(HistoryStep {
            cached: false,
            commit: commit?,
            done: at.saturating_duration_since(asked),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_step_with_no_request_was_cached() {
        let t = Instant::now();
        let mut steps = Steps::default();
        steps.asked(t);
        let step = steps.committed(t + ms(12));
        assert_eq!(
            step,
            Some(HistoryStep {
                cached: true,
                commit: ms(12),
                done: ms(12)
            })
        );
        // Done: the load ending after it reports nothing more.
        assert_eq!(steps.ended(t + ms(20)), None);
    }

    #[test]
    fn a_step_that_requests_its_page_loads_again() {
        let t = Instant::now();
        let mut steps = Steps::default();
        steps.asked(t);
        steps.requested(FORWARD_BACK | 1, t + ms(2));
        assert_eq!(steps.committed(t + ms(150)), None);
        // A second commit, such as after a redirect, keeps the first.
        assert_eq!(steps.committed(t + ms(200)), None);
        let step = steps.ended(t + ms(900));
        assert_eq!(
            step,
            Some(HistoryStep {
                cached: false,
                commit: ms(150),
                done: ms(900)
            })
        );
    }

    #[test]
    fn a_page_going_back_on_its_own_counts_from_its_request() {
        let t = Instant::now();
        let mut steps = Steps::default();
        steps.requested(FORWARD_BACK, t);
        assert_eq!(steps.committed(t + ms(80)), None);
        assert_eq!(steps.ended(t + ms(300)).map(|s| s.cached), Some(false));
    }

    #[test]
    fn other_navigations_are_not_steps() {
        let t = Instant::now();
        let mut steps = Steps::default();
        assert_eq!(steps.committed(t), None);
        steps.asked(t);
        // A typed URL took over before the step committed.
        steps.requested(1, t + ms(5));
        assert_eq!(steps.committed(t + ms(50)), None);
        assert_eq!(steps.ended(t + ms(90)), None);
    }

    #[test]
    fn a_load_that_ends_without_a_commit_is_dropped() {
        let t = Instant::now();
        let mut steps = Steps::default();
        steps.asked(t);
        steps.requested(FORWARD_BACK, t);
        assert_eq!(steps.ended(t + ms(40)), None);
        assert_eq!(steps.committed(t + ms(60)), None);
    }

    #[test]
    fn a_stale_step_is_dropped() {
        let t = Instant::now();
        let mut steps = Steps::default();
        steps.asked(t);
        assert_eq!(steps.committed(t + Duration::from_secs(61)), None);
    }
}
