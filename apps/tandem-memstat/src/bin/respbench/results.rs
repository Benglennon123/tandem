//! What each run measured, and the ranges over runs that the summary prints.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;
use tandem_responsiveness::Tally;
use tandem_responsiveness::report::Summary;

use crate::pages::PageResult;

/// One run of one browser.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunResult {
    /// `tandem` or `chrome`.
    pub(crate) browser: String,
    /// From 1.
    pub(crate) run: usize,
    /// Each page, as the benchmark's copy of the script saw it.
    pub(crate) pages: Vec<PageResult>,
    /// The run summed up: tandem's own input, action and hang timings, with the
    /// pages as measured above, the same way for every browser.
    pub(crate) summary: Summary,
    /// What went wrong, if anything.
    pub(crate) failures: Vec<String>,
}

/// The tally of a run: tandem's own measurements, if any, with its pages replaced
/// by the benchmark's, so every browser's pages are measured alike.
pub(crate) fn run_tally(app: &[Tally], pages: &[PageResult]) -> Tally {
    let mut tally = Tally::default();
    for t in app {
        tally.merge(t);
    }
    tally.pages.clear();
    for page in pages {
        tally.page(&page.site, &page.view);
    }
    tally
}

/// The smallest, median and largest of a number over runs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Range {
    pub(crate) min: f64,
    pub(crate) median: f64,
    pub(crate) max: f64,
}

impl Range {
    fn of(mut values: Vec<f64>) -> Option<Range> {
        if values.is_empty() {
            return None;
        }
        values.sort_by(f64::total_cmp);
        let mid = values.len() / 2;
        let median = if values.len().is_multiple_of(2) {
            f64::midpoint(values[mid - 1], values[mid])
        } else {
            values[mid]
        };
        Some(Range {
            min: values[0],
            median,
            max: values[values.len() - 1],
        })
    }
}

impl std::fmt::Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} ({} to {})",
            round(self.median),
            round(self.min),
            round(self.max)
        )
    }
}

fn round(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// One browser's ranges over its runs.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct BrowserRanges {
    pub(crate) browser: String,
    pub(crate) runs: usize,
    /// Percent of interactions under 50 ms.
    pub(crate) instant_pct: Option<Range>,
    /// Per action: p50 and p95 to frame, in ms.
    pub(crate) actions: BTreeMap<String, (Range, Range)>,
    /// Hangs over 100 ms per run, and the longest.
    pub(crate) hangs: Option<(Range, Range)>,
    /// Per site: INP of the run's view, and long animation frames.
    pub(crate) pages: BTreeMap<String, (Range, Range)>,
    /// INP over all sites: each run's 75th percentile of its views.
    pub(crate) inp_p75: Option<Range>,
}

/// The ranges for each browser in `runs`, in the order they first appear.
pub(crate) fn ranges(runs: &[RunResult]) -> Vec<BrowserRanges> {
    let mut order: Vec<&str> = Vec::new();
    for r in runs {
        if !order.contains(&r.browser.as_str()) {
            order.push(&r.browser);
        }
    }
    order
        .into_iter()
        .map(|browser| {
            let mine: Vec<&RunResult> = runs.iter().filter(|r| r.browser == browser).collect();
            let each = |f: &dyn Fn(&Summary) -> Option<f64>| {
                Range::of(mine.iter().filter_map(|r| f(&r.summary)).collect())
            };
            let mut actions = BTreeMap::new();
            let names: Vec<_> = mine
                .iter()
                .flat_map(|r| r.summary.actions.iter().map(|a| a.action))
                .collect();
            for action in names {
                let row = |r: &Summary| r.actions.iter().find(|a| a.action == action).cloned();
                let p50 = each(&|s| row(s).map(|a| a.to_frame_ms.p50));
                let p95 = each(&|s| row(s).map(|a| a.to_frame_ms.p95));
                if let (Some(p50), Some(p95)) = (p50, p95) {
                    actions.insert(action.name().to_owned(), (p50, p95));
                }
            }
            let mut pages = BTreeMap::new();
            let sites: Vec<String> = mine
                .iter()
                .flat_map(|r| r.summary.pages.iter().map(|p| p.site.clone()))
                .collect();
            for site in sites {
                let row = |r: &Summary| r.pages.iter().find(|p| p.site == site).cloned();
                let inp = each(&|s| {
                    row(s)
                        .filter(|p| p.views_with_inp > 0)
                        .map(|p| p.inp_max_ms as f64)
                });
                let long = each(&|s| row(s).map(|p| p.long_frames as f64));
                if let (Some(inp), Some(long)) = (inp, long) {
                    pages.insert(site, (inp, long));
                }
            }
            let inp_p75 = Range::of(
                mine.iter()
                    .filter_map(|r| {
                        let mut all = tandem_responsiveness::Histogram::default();
                        for p in &r.summary.pages {
                            if p.views_with_inp > 0 {
                                all.record_us(p.inp_max_ms * 1000);
                            }
                        }
                        (!all.is_empty()).then(|| all.percentile_ms(75) as f64)
                    })
                    .collect(),
            );
            // Only tandem measures its own hangs. Other browsers' runs cover no time.
            let timed = mine.iter().any(|r| r.summary.hours > 0.0);
            let hangs = timed
                .then(|| {
                    let count = each(&|s| Some(s.hangs.count as f64))?;
                    let longest = each(&|s| Some(s.hangs.max_ms as f64))?;
                    Some((count, longest))
                })
                .flatten();
            BrowserRanges {
                browser: browser.to_owned(),
                runs: mine.len(),
                instant_pct: each(&|s| s.instant_share.map(|v| v * 100.0)),
                actions,
                hangs,
                pages,
                inp_p75,
            }
        })
        .collect()
}

/// The ranges as text: median, then the smallest and largest run.
pub(crate) fn render(all: &[BrowserRanges]) -> String {
    let mut out = String::new();
    for b in all {
        let _ = writeln!(
            out,
            "{}, {} runs. Median (min to max) over runs.",
            b.browser, b.runs
        );
        if let Some(pct) = b.instant_pct {
            let _ = writeln!(out, "  interactions under 50 ms: {pct} %");
        }
        if let Some(inp) = b.inp_p75 {
            let _ = writeln!(out, "  page INP p75 across sites: {inp} ms");
        }
        if let Some((count, max)) = b.hangs {
            let _ = writeln!(
                out,
                "  hangs over 100 ms per run: {count}, longest {max} ms"
            );
        }
        for (action, (p50, p95)) in &b.actions {
            let _ = writeln!(out, "  {action:<17} p50 {p50} ms, p95 {p95} ms");
        }
        for (site, (inp, long)) in &b.pages {
            let _ = writeln!(out, "  {site:<28} INP {inp} ms, long frames {long}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tandem_responsiveness::report::summarize;
    use tandem_responsiveness::{Action, PageView};

    fn run(n: usize, switch_ms: u64, inp: u32) -> RunResult {
        let mut app = Tally::starting(0, 1);
        app.to = 60;
        app.action(Action::TabSwitch, Some(Duration::from_millis(switch_ms)));
        // tandem's own page numbers are replaced by the benchmark's.
        app.page("ignored.com", &PageView::default());
        let pages = vec![PageResult {
            site: "wiki.localhost".into(),
            view: PageView {
                count: 6,
                interactions: vec![inp],
                ..PageView::default()
            },
        }];
        RunResult {
            browser: "tandem".into(),
            run: n,
            summary: summarize(&[run_tally(&[app], &pages)]),
            pages,
            failures: Vec::new(),
        }
    }

    #[test]
    fn a_run_keeps_the_apps_actions_and_the_benchmarks_pages() {
        let r = run(1, 20, 40);
        assert_eq!(r.summary.actions.len(), 1);
        assert_eq!(r.summary.pages.len(), 1);
        assert_eq!(r.summary.pages[0].site, "wiki.localhost");
        assert_eq!(r.summary.interactions, 7);
    }

    #[test]
    fn ranges_take_the_median_and_extremes() {
        let runs = vec![run(1, 20, 40), run(2, 30, 120), run(3, 10, 80)];
        let all = ranges(&runs);
        assert_eq!(all.len(), 1);
        let b = &all[0];
        let (p50, _) = b.actions["tab_switch"];
        assert!((p50.median - 20.0).abs() < 1.0, "{p50:?}");
        assert!(p50.min < p50.median && p50.median < p50.max);
        let (inp, _) = b.pages["wiki.localhost"];
        assert_eq!((inp.min, inp.median, inp.max), (40.0, 80.0, 120.0));
        assert!(render(&all).contains("tab_switch"));
    }

    #[test]
    fn an_even_count_takes_the_middle_two() {
        let r = Range::of(vec![4.0, 1.0, 3.0, 2.0]);
        assert_eq!(r.map(|r| r.median), Some(2.5));
        assert_eq!(Range::of(Vec::new()), None);
    }
}
