//! When each tab opens and when each measurement is taken, in a run.
//!
//! A session opens tabs one at a time, each on screen for `dwell`, as a person
//! opens them. At each step, such as 10, 30 and 60 tabs, it holds for `hold` so
//! the pages settle, and measures at the end of the hold. After the last step it
//! can leave the browser alone and measure at each point in `idle`, such as 15
//! and 45 minutes. Every browser follows the same schedule.

use std::time::Duration;

use anyhow::bail;
use serde::Serialize;

/// The pacing every run follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Schedule {
    /// How long each new tab is on screen before the next opens.
    pub(crate) dwell: Duration,
    /// The tab counts to measure at, rising.
    pub(crate) steps: Vec<usize>,
    /// How long to wait at each step before measuring.
    pub(crate) hold: Duration,
    /// When to measure while the browser is left alone after the last step,
    /// counted from the last step, rising. Empty for no idle phase.
    pub(crate) idle: Vec<Duration>,
    /// Time between samples.
    pub(crate) interval: Duration,
}

/// A point in the run where a measurement is taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Mark {
    /// What it measures, such as `30 tabs` or `idle 15 min`.
    pub(crate) label: String,
    /// Tabs open at this point.
    pub(crate) tabs: usize,
    /// Seconds from the first tab to the measurement.
    pub(crate) secs: u64,
}

impl Schedule {
    /// Checks the steps against the pages there are.
    pub(crate) fn check(&self, pages: usize) -> anyhow::Result<()> {
        if self.steps.is_empty() {
            bail!("no steps to measure at");
        }
        if self.steps.windows(2).any(|w| w[0] >= w[1]) || self.steps[0] == 0 {
            bail!("steps must rise from 1, such as 10,30,60");
        }
        if self.idle.windows(2).any(|w| w[0] >= w[1])
            || self.idle.first().is_some_and(Duration::is_zero)
        {
            bail!("idle times must rise from above zero, such as 15,45");
        }
        if self.tabs() > pages {
            bail!(
                "the last step needs {} tabs but there are {pages} pages",
                self.tabs()
            );
        }
        Ok(())
    }

    /// Tabs opened in a run: the last step.
    pub(crate) fn tabs(&self) -> usize {
        self.steps.last().copied().unwrap_or(0)
    }

    /// The wait before each tab after the first, from the tab before it.
    pub(crate) fn gaps(&self) -> Vec<Duration> {
        (1..self.tabs())
            .map(|k| {
                // Tab k opens once k tabs are open. A step at k holds first.
                let hold = if self.steps.contains(&k) {
                    self.hold
                } else {
                    Duration::ZERO
                };
                self.dwell + hold
            })
            .collect()
    }

    /// Where the run measures, in order.
    pub(crate) fn marks(&self) -> Vec<Mark> {
        let mut marks = Vec::new();
        let mut at = Duration::ZERO;
        let mut opened = 0;
        for &step in &self.steps {
            at += self.dwell * u32::try_from(step - opened).unwrap_or(u32::MAX);
            at += self.hold;
            opened = step;
            marks.push(Mark {
                label: format!("{step} tabs"),
                tabs: step,
                secs: at.as_secs(),
            });
        }
        let away = at;
        for idle in &self.idle {
            marks.push(Mark {
                label: format!("idle {} min", idle.as_secs() / 60),
                tabs: opened,
                secs: (away + *idle).as_secs(),
            });
        }
        marks
    }

    /// Seconds from the first tab to the end of the last step, where the idle
    /// phase starts. Until then a person would have the browser in front.
    pub(crate) fn idle_starts(&self) -> u64 {
        // The step marks come first, one per step.
        self.marks()
            .get(self.steps.len().saturating_sub(1))
            .map_or(0, |m| m.secs)
    }

    /// How long a run lasts from the first tab, with one more sample at the end.
    pub(crate) fn length(&self) -> Duration {
        let last = self.marks().last().map_or(0, |m| m.secs);
        Duration::from_secs(last) + self.interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Schedule {
        Schedule {
            dwell: Duration::from_secs(5),
            steps: vec![2, 4],
            hold: Duration::from_secs(60),
            idle: vec![Duration::from_secs(600), Duration::from_secs(1200)],
            interval: Duration::from_secs(5),
        }
    }

    #[test]
    fn a_step_holds_before_the_next_tab() {
        let secs: Vec<u64> = session().gaps().iter().map(Duration::as_secs).collect();
        // Tabs 2, 3 and 4 open after tab 1. The step at 2 tabs holds before tab 3.
        assert_eq!(secs, [5, 65, 5]);
    }

    #[test]
    fn marks_fall_at_the_end_of_each_hold_and_the_idle() {
        let marks = session().marks();
        let at: Vec<(&str, usize, u64)> = marks
            .iter()
            .map(|m| (m.label.as_str(), m.tabs, m.secs))
            .collect();
        // Tab 2 is shown 5 to 10 s, held to 70 s. Tab 4 is shown 75 to 80 s, held to 140 s.
        assert_eq!(
            at,
            [
                ("2 tabs", 2, 70),
                ("4 tabs", 4, 140),
                ("idle 10 min", 4, 740),
                ("idle 20 min", 4, 1340)
            ]
        );
        assert_eq!(session().length(), Duration::from_secs(1345));
        assert_eq!(session().idle_starts(), 140);
    }

    #[test]
    fn gaps_agree_with_marks() {
        let s = session();
        // The third tab opens at the end of the first hold.
        let third: Duration = s.gaps().iter().take(2).sum();
        assert_eq!(third.as_secs(), s.marks()[0].secs);
    }

    #[test]
    fn no_idle_means_no_idle_mark() {
        let s = Schedule {
            idle: Vec::new(),
            ..session()
        };
        assert_eq!(s.marks().len(), 2);
        assert_eq!(s.idle_starts(), 140);
    }

    #[test]
    fn steps_must_rise_and_fit_the_pages() {
        let s = |steps: Vec<usize>| Schedule { steps, ..session() };
        assert!(s(vec![2, 4]).check(4).is_ok());
        assert!(s(vec![2, 4]).check(3).is_err());
        assert!(s(vec![4, 2]).check(9).is_err());
        assert!(s(vec![0, 2]).check(9).is_err());
        assert!(s(vec![]).check(9).is_err());
        let idle = |idle: Vec<u64>| Schedule {
            idle: idle.into_iter().map(Duration::from_secs).collect(),
            ..session()
        };
        assert!(idle(vec![900, 2700]).check(4).is_ok());
        assert!(idle(vec![2700, 900]).check(4).is_err());
        assert!(idle(vec![0, 900]).check(4).is_err());
    }
}
