//! The replay: feeds the human's visits, in order, through a predictor and
//! counts what loading ahead would have done. Deterministic, and seconds on a
//! year of history, so a predictor can be tuned without a browser.
//!
//! Before each visit the predictor sees only what came before it. Two moments:
//!
//! - [`Moment::Typed`]: the human types the page's address in the command bar,
//!   one character at a time. After each character the chosen pages load, and a
//!   page that drops out is wasted. A hit is the visited page loaded when the
//!   last character is typed. History does not say which visits came from the
//!   bar, so every visit counts. Read the rates as a comparison, not a forecast.
//! - [`Moment::Idle`]: on each page, with nothing typed, the chosen pages load
//!   and wait for the next visit. A hit is the next visit, within the session gap.
//!
//! The report never holds a URL, only counts.

use std::ops::Range;
use std::time::SystemTime;

use super::learned::SESSION_GAP;
use super::{Budget, Candidate, Context, Learned, MB, Predictor, choose, same_page};

/// When the predictor is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// While typing the address, up to this many characters.
    Typed {
        /// Characters typed before Return.
        chars: usize,
    },
    /// On a page, with nothing typed.
    Idle,
}

/// What loading ahead would have done over a replay.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Report {
    /// Visits replayed.
    pub navigations: u32,
    /// Visits to a page visited before: the most a predictor from history can hit.
    pub repeats: u32,
    /// Visits whose page was loaded ahead.
    pub hits: u32,
    /// Pages loaded ahead.
    pub loads: u32,
    /// Bytes loaded ahead, summed.
    pub bytes: u64,
    /// The most pages loading ahead at once.
    pub peak_pages: usize,
    /// The most bytes loading ahead at once.
    pub peak_bytes: u64,
    /// Decisions that went over the budget. Always 0.
    pub over_budget: u32,
}

impl Report {
    /// Hits per visit.
    #[must_use]
    pub fn hit_rate(&self) -> f64 {
        ratio(self.hits, self.navigations)
    }

    /// Hits per visit to a page seen before.
    #[must_use]
    pub fn coverage(&self) -> f64 {
        ratio(self.hits, self.repeats)
    }

    /// Loads that were not opened.
    #[must_use]
    pub fn wasted(&self) -> u32 {
        self.loads.saturating_sub(self.hits)
    }

    /// Hits per load.
    #[must_use]
    pub fn precision(&self) -> f64 {
        ratio(self.hits, self.loads)
    }

    /// Megabytes loaded ahead per visit, on average.
    #[must_use]
    pub fn mb_per_navigation(&self) -> f64 {
        if self.navigations == 0 {
            return 0.0;
        }
        self.bytes as f64 / MB as f64 / f64::from(self.navigations)
    }

    /// Hit rate per megabyte spent per visit: the score predictors are ranked by.
    /// Hits for each gigabyte loaded ahead, which comes to the same order.
    #[must_use]
    pub fn hits_per_gb(&self) -> f64 {
        if self.bytes == 0 {
            return 0.0;
        }
        f64::from(self.hits) / (self.bytes as f64 / (1024.0 * MB as f64))
    }
}

fn ratio(a: u32, b: u32) -> f64 {
    if b == 0 {
        0.0
    } else {
        f64::from(a) / f64::from(b)
    }
}

/// Replays `visits`, oldest first, through `predictor` at `moment` within `budget`.
#[must_use]
pub fn replay(
    visits: &[(&str, SystemTime)],
    predictor: &dyn Predictor,
    moment: Moment,
    budget: &Budget,
) -> Report {
    replay_counting(visits, 0..visits.len(), predictor, moment, budget)
}

/// Like [`replay`], but counts only the visits in `counted`. The predictor still
/// learns from every visit before them, so settings tuned on one part of a
/// history can be checked on a part they never saw.
#[must_use]
pub fn replay_counting(
    visits: &[(&str, SystemTime)],
    counted: Range<usize>,
    predictor: &dyn Predictor,
    moment: Moment,
    budget: &Budget,
) -> Report {
    let mut learned = Learned::default();
    let mut report = Report::default();
    let mut prev: Option<(&str, SystemTime)> = None;
    for (i, &(url, at)) in visits.iter().enumerate().take(counted.end) {
        if i < counted.start {
            learned.observe(url, at);
            prev = Some((url, at));
            continue;
        }
        let current = prev
            .filter(|(_, then)| at.duration_since(*then).unwrap_or_default() <= SESSION_GAP)
            .map(|(u, _)| u);
        report.navigations += 1;
        if learned.id(url).is_some() {
            report.repeats += 1;
        }
        let hit = match moment {
            Moment::Typed { chars } => typed(
                &learned,
                url,
                at,
                current,
                chars,
                predictor,
                budget,
                &mut report,
            ),
            // On the page before, whatever loads waits for this visit. Past the
            // session gap it was wasted.
            Moment::Idle => prev.is_some_and(|(on, then)| {
                let ctx = Context {
                    current: Some(on),
                    typed: None,
                    hovered: None,
                    now: then,
                    learned: &learned,
                };
                let chosen = decide(predictor, &ctx, budget, &mut report);
                count_loads(&chosen, &[], &mut report);
                current.is_some() && holds(&chosen, url)
            }),
        };
        if hit {
            report.hits += 1;
        }
        learned.observe(url, at);
        prev = Some((url, at));
    }
    report
}

/// Types `url`'s address one character at a time and loads what is chosen after each.
#[allow(clippy::too_many_arguments)]
fn typed(
    learned: &Learned,
    url: &str,
    at: SystemTime,
    current: Option<&str>,
    chars: usize,
    predictor: &dyn Predictor,
    budget: &Budget,
    report: &mut Report,
) -> bool {
    let address = super::address(url);
    let mut loaded: Vec<Candidate> = Vec::new();
    for (end, ch) in address.char_indices().take(chars) {
        let typed = &address[..end + ch.len_utf8()];
        let ctx = Context {
            current,
            typed: Some(typed),
            hovered: None,
            now: at,
            learned,
        };
        let chosen = decide(predictor, &ctx, budget, report);
        count_loads(&chosen, &loaded, report);
        loaded = chosen;
    }
    holds(&loaded, url)
}

fn decide(
    predictor: &dyn Predictor,
    ctx: &Context<'_>,
    budget: &Budget,
    report: &mut Report,
) -> Vec<Candidate> {
    let chosen = choose(predictor.candidates(ctx), budget);
    let bytes: u64 = chosen.iter().map(|c| c.bytes).sum();
    if chosen.len() > budget.pages || bytes > budget.bytes {
        report.over_budget += 1;
    }
    report.peak_pages = report.peak_pages.max(chosen.len());
    report.peak_bytes = report.peak_bytes.max(bytes);
    chosen
}

/// Counts the pages in `chosen` that were not already loading.
fn count_loads(chosen: &[Candidate], loading: &[Candidate], report: &mut Report) {
    for c in chosen {
        if !holds(loading, &c.url) {
            report.loads += 1;
            report.bytes = report.bytes.saturating_add(c.bytes);
        }
    }
}

fn holds(loaded: &[Candidate], url: &str) -> bool {
    loaded.iter().any(|c| same_page(&c.url, url))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::super::{Blend, CommandBar, PAGE_BYTES, Share};
    use super::*;

    fn at(mins: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_000_000_000 + mins * 60)
    }

    /// Thirty days of a routine: mail, then calendar, then one of a few docs pages,
    /// and now and then a page never seen before.
    fn month() -> Vec<(String, SystemTime)> {
        let mut out = Vec::new();
        for day in 0..30u64 {
            let t = day * 24 * 60 + 8 * 60;
            out.push(("https://mail.test/".to_owned(), at(t)));
            out.push(("https://calendar.test/".to_owned(), at(t + 2)));
            out.push((format!("https://docs.test/{}", day % 3), at(t + 5)));
            out.push((format!("https://fresh{day}.test/"), at(t + 9)));
        }
        out
    }

    fn run(p: &dyn Predictor, moment: Moment) -> Report {
        let visits = month();
        let refs: Vec<(&str, SystemTime)> = visits.iter().map(|(u, t)| (u.as_str(), *t)).collect();
        replay(&refs, p, moment, &Budget::ONE)
    }

    #[test]
    fn the_baseline_hits_routine_pages_once_typed() {
        let r = run(&CommandBar, Moment::Typed { chars: 3 });
        assert_eq!(r.navigations, 120);
        // Mail and calendar from the second day, the docs pages once seen twice.
        assert!(r.hits >= 50, "{r:?}");
        assert_eq!(r.over_budget, 0);
        assert!(r.peak_pages <= 1);
    }

    #[test]
    fn idle_prediction_needs_a_current_page() {
        assert_eq!(run(&CommandBar, Moment::Idle).loads, 0);
        let r = run(&Blend::default(), Moment::Idle);
        // Calendar after mail is learned in two days.
        assert!(r.hits >= 25, "{r:?}");
        assert!(r.precision() > 0.5, "{r:?}");
    }

    #[test]
    fn replay_is_deterministic() {
        let a = run(&Blend::default(), Moment::Typed { chars: 3 });
        let b = run(&Blend::default(), Moment::Typed { chars: 3 });
        assert_eq!(a, b);
    }

    #[test]
    fn the_budget_holds_over_a_replay() {
        let budget = Budget {
            pages: 2,
            bytes: 2 * PAGE_BYTES,
            min_confidence: 0.0,
        };
        let visits = month();
        let refs: Vec<(&str, SystemTime)> = visits.iter().map(|(u, t)| (u.as_str(), *t)).collect();
        for p in [
            &Share::default() as &dyn Predictor,
            &Blend::default(),
            &CommandBar,
        ] {
            for m in [Moment::Typed { chars: 4 }, Moment::Idle] {
                let r = replay(&refs, p, m, &budget);
                assert_eq!(r.over_budget, 0);
                assert!(r.peak_pages <= 2 && r.peak_bytes <= 2 * PAGE_BYTES);
                assert_eq!(r.bytes, u64::from(r.loads) * PAGE_BYTES);
            }
        }
    }

    #[test]
    fn counting_a_later_part_learns_from_the_earlier() {
        let visits = month();
        let refs: Vec<(&str, SystemTime)> = visits.iter().map(|(u, t)| (u.as_str(), *t)).collect();
        let whole = replay(&refs, &CommandBar, Moment::Typed { chars: 3 }, &Budget::ONE);
        let first = replay_counting(
            &refs,
            0..60,
            &CommandBar,
            Moment::Typed { chars: 3 },
            &Budget::ONE,
        );
        let second = replay_counting(
            &refs,
            60..120,
            &CommandBar,
            Moment::Typed { chars: 3 },
            &Budget::ONE,
        );
        assert_eq!(first.navigations + second.navigations, whole.navigations);
        assert_eq!(first.hits + second.hits, whole.hits);
        assert_eq!(first.loads + second.loads, whole.loads);
    }

    #[test]
    fn report_rates() {
        let r = Report {
            navigations: 10,
            hits: 4,
            loads: 8,
            bytes: 8 * PAGE_BYTES,
            ..Report::default()
        };
        assert_eq!(r.wasted(), 4);
        assert!((r.hit_rate() - 0.4).abs() < 1e-9);
        assert!((r.precision() - 0.5).abs() < 1e-9);
        assert!((r.hits_per_gb() - 4.0 / (480.0 / 1024.0)).abs() < 1e-9);
    }
}
