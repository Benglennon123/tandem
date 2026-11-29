//! Plain logic behind page load timing: how long from a load starting to the new
//! page committing, and to the load ending.
//!
//! Chromium reports a load starting before any request goes out, the main frame
//! committing once the new document replaces the old one, and the load ending once
//! the page and its subresources are in. The commit is the first moment the human
//! can see the new page, so it is the number that says whether a page felt instant.
//!
//! No CEF types, so it is tested in every build. `embed::load` drives it and logs
//! each load under `tandem::perf` as `what=page load`.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::time::{Duration, Instant};

/// One page's load clock.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct LoadClock {
    /// When the current load started, if one is running.
    started: Option<Instant>,
    /// How long after the start the main frame committed, if it has.
    commit: Option<Duration>,
}

/// One finished load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LoadTime {
    /// From the start to the main frame's commit. None when nothing committed, as
    /// for a load that failed, or one in the same document.
    pub commit: Option<Duration>,
    /// From the start to the load ending.
    pub done: Duration,
}

impl LoadClock {
    /// A load started. A start while one runs, such as a redirect, keeps the
    /// first one's clock.
    pub(crate) fn started(&mut self, at: Instant) {
        if self.started.is_none() {
            self.started = Some(at);
            self.commit = None;
        }
    }

    /// The main frame committed. Only the first commit of a load counts.
    pub(crate) fn committed(&mut self, at: Instant) {
        if let (Some(started), None) = (self.started, self.commit) {
            self.commit = Some(at.saturating_duration_since(started));
        }
    }

    /// The load ended. Returns its times, or None if no load was running.
    pub(crate) fn ended(&mut self, at: Instant) -> Option<LoadTime> {
        let started = self.started.take()?;
        Some(LoadTime {
            commit: self.commit.take(),
            done: at.saturating_duration_since(started),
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
    fn times_the_commit_and_the_end() {
        let t = Instant::now();
        let mut clock = LoadClock::default();
        clock.started(t);
        clock.committed(t + ms(80));
        let time = clock.ended(t + ms(300));
        assert_eq!(
            time,
            Some(LoadTime {
                commit: Some(ms(80)),
                done: ms(300)
            })
        );
    }

    #[test]
    fn a_second_start_keeps_the_first_clock() {
        let t = Instant::now();
        let mut clock = LoadClock::default();
        clock.started(t);
        clock.started(t + ms(50));
        clock.committed(t + ms(90));
        clock.committed(t + ms(120));
        let time = clock.ended(t + ms(200));
        assert_eq!(time.map(|l| l.commit), Some(Some(ms(90))));
        assert_eq!(time.map(|l| l.done), Some(ms(200)));
    }

    #[test]
    fn a_load_with_no_commit_has_none() {
        let t = Instant::now();
        let mut clock = LoadClock::default();
        clock.started(t);
        assert_eq!(clock.ended(t + ms(40)).and_then(|l| l.commit), None);
    }

    #[test]
    fn an_end_without_a_start_is_nothing() {
        let mut clock = LoadClock::default();
        clock.committed(Instant::now());
        assert_eq!(clock.ended(Instant::now()), None);
    }

    #[test]
    fn each_load_starts_fresh() {
        let t = Instant::now();
        let mut clock = LoadClock::default();
        clock.started(t);
        clock.committed(t + ms(10));
        clock.ended(t + ms(20));
        clock.started(t + ms(100));
        let time = clock.ended(t + ms(150));
        assert_eq!(
            time,
            Some(LoadTime {
                commit: None,
                done: ms(50)
            })
        );
    }
}
