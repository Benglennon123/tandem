//! The runs summed up: per label and source, the share of navigations under
//! 50 ms and 100 ms, the median and 95th percentile, how pages were served,
//! and memory. In A/B mode, B minus A per round, with its spread. Pure.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use crate::record::{Ahead, Nav, Run, Served, Source};
use crate::{app, open, walk};

/// Navigations of one source, summed up.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Stats {
    /// Navigations, shown or not.
    pub(crate) n: usize,
    /// Those that never showed in time.
    pub(crate) missed: usize,
    /// Share shown within 50 ms, of all, missed included.
    pub(crate) under_50: f64,
    /// Share shown within 100 ms.
    pub(crate) under_100: f64,
    /// Median, of those shown, in ms.
    pub(crate) p50: Option<f64>,
    /// 95th percentile, of those shown, in ms.
    pub(crate) p95: Option<f64>,
    /// Mean, of those shown, in ms. Steadier than the median over few
    /// navigations, so A/B mode prints it too.
    pub(crate) mean: Option<f64>,
    /// How many were served each way.
    pub(crate) served: BTreeMap<Served, usize>,
}

impl Stats {
    /// Sums up `navs`.
    pub(crate) fn of<'a>(navs: impl IntoIterator<Item = &'a Nav>) -> Stats {
        let mut times = Vec::new();
        let mut n = 0;
        let mut served = BTreeMap::new();
        for nav in navs.into_iter().filter(|n| n.sent) {
            n += 1;
            if let Some(ms) = nav.ms {
                times.push(ms);
            }
            if let Some(s) = nav.served {
                *served.entry(s).or_insert(0) += 1;
            }
        }
        times.sort_by(f64::total_cmp);
        let share = |limit: f64| {
            if n == 0 {
                0.0
            } else {
                times.iter().filter(|&&t| t < limit).count() as f64 / n as f64
            }
        };
        Stats {
            n,
            missed: n - times.len(),
            under_50: share(50.0),
            under_100: share(100.0),
            p50: percentile(&times, 0.5),
            p95: percentile(&times, 0.95),
            mean: (!times.is_empty()).then(|| times.iter().sum::<f64>() / times.len() as f64),
            served,
        }
    }
}

/// The nearest-rank percentile `q` of sorted `values`.
pub(crate) fn percentile(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (q * sorted.len() as f64).ceil() as usize;
    Some(sorted[rank.clamp(1, sorted.len()) - 1])
}

/// The median of `values`, which need not be sorted.
pub(crate) fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        f64::midpoint(values[mid - 1], values[mid])
    } else {
        values[mid]
    })
}

/// The smallest, median and largest of some values.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Spread {
    /// The smallest.
    pub(crate) min: f64,
    /// The median.
    pub(crate) median: f64,
    /// The largest.
    pub(crate) max: f64,
}

impl Spread {
    /// The spread of `values`, `None` if there are none.
    pub(crate) fn of(values: Vec<f64>) -> Option<Spread> {
        let min = values.iter().copied().reduce(f64::min)?;
        let max = values.iter().copied().reduce(f64::max)?;
        Some(Spread {
            min,
            median: median(values)?,
            max,
        })
    }
}

/// One label's runs summed up.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct LabelSummary {
    /// `tandem`, `chrome`, `A` or `B`.
    pub(crate) label: String,
    /// Runs pooled.
    pub(crate) runs: usize,
    /// Per source, every run's navigations pooled.
    pub(crate) sources: BTreeMap<Source, Stats>,
    /// Memory at the end of each run, in MB.
    pub(crate) memory_end_mb: Option<Spread>,
    /// The peak of each run, in MB.
    pub(crate) memory_peak_mb: Option<Spread>,
    /// CPU time of each run, in seconds.
    pub(crate) cpu_s: Option<Spread>,
    /// Pages loaded ahead and the requests clicks cost, over every run.
    pub(crate) ahead: Ahead,
    /// The history walk's steps and why the back/forward cache missed, if it
    /// ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) walk: Option<walk::Tally>,
    /// The app phase's clicks, if it ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) app: Option<app::Tally>,
    /// The open benchmark's visits, if it ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) open: Option<open::Tally>,
}

/// Labels in the order they first ran.
fn labels(runs: &[Run]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for run in runs {
        if !seen.contains(&run.label) {
            seen.push(run.label.clone());
        }
    }
    seen
}

/// Every label summed up.
pub(crate) fn summarize(runs: &[Run]) -> Vec<LabelSummary> {
    labels(runs)
        .into_iter()
        .map(|label| {
            let mine: Vec<&Run> = runs.iter().filter(|r| r.label == label).collect();
            let sources = Source::ALL
                .iter()
                .map(|&source| {
                    let navs = mine
                        .iter()
                        .flat_map(|r| r.navs.iter().filter(move |n| n.source == source));
                    (source, Stats::of(navs))
                })
                .filter(|(_, stats)| stats.n > 0)
                .collect();
            LabelSummary {
                runs: mine.len(),
                sources,
                memory_end_mb: Spread::of(mine.iter().map(|r| r.memory.end_mb).collect()),
                memory_peak_mb: Spread::of(mine.iter().map(|r| r.memory.peak_mb).collect()),
                cpu_s: Spread::of(mine.iter().map(|r| r.memory.cpu_s).collect()),
                ahead: mine
                    .iter()
                    .fold(Ahead::default(), |sum, r| sum.plus(r.ahead)),
                walk: walk::tally(mine.iter().copied()),
                app: app::tally(mine.iter().flat_map(|r| &r.app)),
                open: open::tally(mine.iter().flat_map(|r| &r.open)),
                label,
            }
        })
        .collect()
}

/// B minus A for one source, over rounds.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SourceDiff {
    /// The change in the median, in ms. Below 0 is faster.
    pub(crate) p50_ms: Option<Spread>,
    /// The change in the mean, in ms.
    pub(crate) mean_ms: Option<Spread>,
    /// The change in the share under 50 ms, in points. Above 0 is better.
    pub(crate) under_50_points: Option<Spread>,
}

/// B minus A, per round, with its spread.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Diff {
    /// Rounds with both an A and a B run.
    pub(crate) rounds: usize,
    /// Per source, plus every source together under `None`.
    pub(crate) sources: Vec<(Option<Source>, SourceDiff)>,
    /// The change in memory at the end, in MB.
    pub(crate) memory_end_mb: Option<Spread>,
    /// The change in peak memory, in MB.
    pub(crate) memory_peak_mb: Option<Spread>,
    /// The change in CPU time, in seconds.
    pub(crate) cpu_s: Option<Spread>,
    /// The change in memory at the end, by process role, in MB.
    pub(crate) memory_end_by_role_mb: Vec<(String, Option<Spread>)>,
    /// The change in CPU time, by process role, in seconds.
    pub(crate) cpu_by_role_s: Vec<(String, Option<Spread>)>,
}

/// B minus A in each round both ran, labels `a` and `b`.
pub(crate) fn diff(runs: &[Run], a: &str, b: &str) -> Diff {
    let pairs: Vec<(&Run, &Run)> = runs
        .iter()
        .filter(|r| r.label == a)
        .filter_map(|ra| {
            runs.iter()
                .find(|rb| rb.label == b && rb.round == ra.round)
                .map(|rb| (ra, rb))
        })
        .collect();
    let mut sources = Vec::new();
    let keys = std::iter::once(None).chain(Source::ALL.iter().copied().map(Some));
    for key in keys {
        let pick = |run: &Run| {
            Stats::of(
                run.navs
                    .iter()
                    .filter(|n| key.is_none_or(|s| n.source == s))
                    .collect::<Vec<_>>(),
            )
        };
        let stats: Vec<(Stats, Stats)> = pairs
            .iter()
            .map(|(ra, rb)| (pick(ra), pick(rb)))
            .filter(|(sa, sb)| sa.n > 0 && sb.n > 0)
            .collect();
        if stats.is_empty() {
            continue;
        }
        let p50 = stats
            .iter()
            .filter_map(|(sa, sb)| Some(sb.p50? - sa.p50?))
            .collect();
        let mean = stats
            .iter()
            .filter_map(|(sa, sb)| Some(sb.mean? - sa.mean?))
            .collect();
        let under = stats
            .iter()
            .map(|(sa, sb)| (sb.under_50 - sa.under_50) * 100.0)
            .collect();
        sources.push((
            key,
            SourceDiff {
                p50_ms: Spread::of(p50),
                mean_ms: Spread::of(mean),
                under_50_points: Spread::of(under),
            },
        ));
    }
    Diff {
        rounds: pairs.len(),
        sources,
        memory_end_mb: Spread::of(
            pairs
                .iter()
                .map(|(ra, rb)| rb.memory.end_mb - ra.memory.end_mb)
                .collect(),
        ),
        memory_peak_mb: Spread::of(
            pairs
                .iter()
                .map(|(ra, rb)| rb.memory.peak_mb - ra.memory.peak_mb)
                .collect(),
        ),
        cpu_s: Spread::of(
            pairs
                .iter()
                .map(|(ra, rb)| rb.memory.cpu_s - ra.memory.cpu_s)
                .collect(),
        ),
        memory_end_by_role_mb: role_diffs(&pairs, |m| &m.end_by_role_mb),
        cpu_by_role_s: role_diffs(&pairs, |m| &m.cpu_by_role_s),
    }
}

/// B minus A, per process role either run measured, of the figures `pick`
/// reads from a run's memory.
fn role_diffs(
    pairs: &[(&Run, &Run)],
    pick: impl Fn(&crate::record::Memory) -> &BTreeMap<String, f64>,
) -> Vec<(String, Option<Spread>)> {
    let roles: std::collections::BTreeSet<&String> = pairs
        .iter()
        .flat_map(|(ra, rb)| pick(&ra.memory).keys().chain(pick(&rb.memory).keys()))
        .collect();
    roles
        .into_iter()
        .map(|role| {
            let of = |r: &Run| pick(&r.memory).get(role).copied().unwrap_or(0.0);
            let changes = pairs.iter().map(|(ra, rb)| of(rb) - of(ra)).collect();
            (role.clone(), Spread::of(changes))
        })
        .collect()
}

fn ms(value: Option<f64>) -> String {
    value.map_or_else(|| "-".into(), |v| format!("{v:.0}"))
}

fn pct(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn spread(s: Option<Spread>, unit: &str) -> String {
    s.map_or_else(
        || "-".into(),
        |s| format!("{:+.0}{unit} ({:+.0} to {:+.0})", s.median, s.min, s.max),
    )
}

/// The summary as a short table that fits on a screen.
pub(crate) fn render(summaries: &[LabelSummary]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<10} {:<11} {:>4} {:>6} {:>6} {:>6} {:>6}  served",
        "", "source", "n", "<50ms", "<100ms", "p50", "p95"
    );
    for s in summaries {
        for (source, stats) in &s.sources {
            let served: Vec<String> = stats
                .served
                .iter()
                .map(|(k, v)| format!("{} {v}", k.label()))
                .chain((stats.missed > 0).then(|| format!("missed {}", stats.missed)))
                .collect();
            let _ = writeln!(
                out,
                "{:<10} {:<11} {:>4} {:>6} {:>6} {:>6} {:>6}  {}",
                s.label,
                source.label(),
                stats.n,
                pct(stats.under_50),
                pct(stats.under_100),
                ms(stats.p50),
                ms(stats.p95),
                served.join(", ")
            );
        }
    }
    let _ = writeln!(
        out,
        "\nmemory, whole process tree, median over runs (range)"
    );
    for s in summaries {
        let mb = |x: Option<Spread>| {
            x.map_or_else(
                || "-".into(),
                |x| format!("{:.0} MB ({:.0} to {:.0})", x.median, x.min, x.max),
            )
        };
        let _ = writeln!(
            out,
            "{:<10} end {}, peak {}, cpu {}, {} runs",
            s.label,
            mb(s.memory_end_mb),
            mb(s.memory_peak_mb),
            s.cpu_s.map_or_else(
                || "-".into(),
                |x| format!("{:.1} s ({:.1} to {:.1})", x.median, x.min, x.max)
            ),
            s.runs
        );
    }
    let _ = writeln!(out, "\npages loaded ahead, every run");
    for s in summaries {
        let a = s.ahead;
        let _ = writeln!(
            out,
            "{:<10} loaded {}, opened {}, not opened {}; prerendered {}, shown {}, wasted {}",
            s.label,
            a.loaded,
            a.opened,
            a.loaded.saturating_sub(a.opened),
            a.prerenders,
            a.prerenders_shown,
            a.prerenders.saturating_sub(a.prerenders_shown)
        );
    }
    let _ = writeln!(
        out,
        "\nrequests to the site per click, every run (the replay's count)"
    );
    for s in summaries {
        let a = s.ahead;
        let per = |n: usize| {
            if a.clicks == 0 {
                0.0
            } else {
                n as f64 / a.clicks as f64
            }
        };
        let _ = writeln!(
            out,
            "{:<10} clicks {}, requests {:.1}, prefetches {:.2}, wasted prefetches {:.2}",
            s.label,
            a.clicks,
            per(a.requests),
            per(a.prefetches),
            per(a.wasted)
        );
    }
    if summaries.iter().any(|s| s.walk.is_some()) {
        let _ = writeln!(
            out,
            "\nback/forward cache in the history walk, every run, and why it missed"
        );
        for s in summaries {
            if let Some(t) = &s.walk {
                out.push_str(&walk::render(&s.label, t));
            }
        }
    }
    if summaries.iter().any(|s| s.app.is_some()) {
        let _ = writeln!(
            out,
            "\nclicks that stay in their document, in ms from the button going up"
        );
        for s in summaries {
            if let Some(t) = &s.app {
                out.push_str(&app::render(&s.label, t));
            }
        }
    }
    if summaries.iter().any(|s| s.open.is_some()) {
        let _ = writeln!(
            out,
            "
opening web apps, in ms from the input: cold, back in the live tab, return in a fresh renderer"
        );
        for s in summaries {
            if let Some(t) = &s.open {
                out.push_str(&open::render(&s.label, t));
            }
        }
    }
    out
}

/// The A/B difference as text.
pub(crate) fn render_diff(diff: &Diff, a: &str, b: &str) -> String {
    let mut out = format!(
        "\n{b} minus {a}, median over {} rounds (range). Below 0 ms is faster.\n",
        diff.rounds
    );
    for (source, d) in &diff.sources {
        let _ = writeln!(
            out,
            "{:<11} p50 {}, mean {}, under 50 ms {}",
            source.map_or("all", Source::label),
            spread(d.p50_ms, " ms"),
            spread(d.mean_ms, " ms"),
            spread(d.under_50_points, " pts"),
        );
    }
    let _ = writeln!(
        out,
        "{:<11} end {}, peak {}",
        "memory",
        spread(diff.memory_end_mb, " MB"),
        spread(diff.memory_peak_mb, " MB")
    );
    let _ = writeln!(
        out,
        "{:<11} {}",
        "cpu",
        diff.cpu_s.map_or_else(
            || "-".into(),
            |s| format!("{:+.1} s ({:+.1} to {:+.1})", s.median, s.min, s.max)
        )
    );
    for (role, change) in &diff.memory_end_by_role_mb {
        let _ = writeln!(out, "{:<11} end {}", role, spread(*change, " MB"));
    }
    for (role, change) in &diff.cpu_by_role_s {
        let _ = writeln!(
            out,
            "{:<11} cpu {}",
            role,
            change.map_or_else(
                || "-".into(),
                |s| format!("{:+.1} s ({:+.1} to {:+.1})", s.median, s.min, s.max)
            )
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Memory;

    fn nav(source: Source, ms: Option<f64>) -> Nav {
        Nav {
            site: "a".into(),
            source,
            url: String::new(),
            ms,
            served: ms.map(|_| Served::Cold),
            visible: true,
            clock_offset_ms: 0.0,
            error: None,
            live_ms: None,
            sent: true,
            walk: None,
        }
    }

    fn run(label: &str, round: usize, link: &[f64], end_mb: f64) -> Run {
        Run {
            label: label.into(),
            browser: "tandem".into(),
            env: Vec::new(),
            round,
            launch_ms: None,
            wall_ms: 0.0,
            navs: link.iter().map(|&t| nav(Source::Link, Some(t))).collect(),
            memory: Memory {
                cpu_s: 0.0,
                end_mb,
                peak_mb: end_mb + 10.0,
                end_by_role_mb: Default::default(),
                cpu_by_role_s: Default::default(),
            },
            ahead: crate::record::Ahead::default(),
            app: Vec::new(),
            open: Vec::new(),
        }
    }

    #[test]
    fn percentiles_are_nearest_rank() {
        let v: Vec<f64> = (1..=20).map(f64::from).collect();
        assert_eq!(percentile(&v, 0.5), Some(10.0));
        assert_eq!(percentile(&v, 0.95), Some(19.0));
        assert_eq!(percentile(&[7.0], 0.95), Some(7.0));
        assert_eq!(percentile(&[], 0.5), None);
    }

    #[test]
    fn missed_navigations_count_against_the_shares() {
        let navs = [
            nav(Source::Link, Some(20.0)),
            nav(Source::Link, Some(70.0)),
            nav(Source::Link, Some(200.0)),
            nav(Source::Link, None),
        ];
        let stats = Stats::of(&navs);
        assert_eq!((stats.n, stats.missed), (4, 1));
        assert!((stats.under_50 - 0.25).abs() < 1e-9);
        assert!((stats.under_100 - 0.5).abs() < 1e-9);
        assert_eq!(stats.p50, Some(70.0));
        assert_eq!(stats.mean, Some(290.0 / 3.0));
        assert_eq!(stats.served.get(&Served::Cold), Some(&3));
    }

    #[test]
    fn labels_pool_their_runs() {
        let runs = [
            run("tandem", 1, &[10.0, 30.0], 500.0),
            run("chrome", 1, &[60.0], 400.0),
            run("tandem", 2, &[90.0], 520.0),
        ];
        let all = summarize(&runs);
        assert_eq!(all[0].label, "tandem");
        assert_eq!(all[0].runs, 2);
        assert_eq!(all[0].sources[&Source::Link].n, 3);
        assert_eq!(all[0].memory_end_mb.map(|s| s.median), Some(510.0));
        let text = render(&all);
        assert!(text.contains("link click"));
        assert!(text.contains("end 510 MB (500 to 520)"));
    }

    #[test]
    fn the_diff_is_b_minus_a_per_round() {
        let runs = [
            run("A", 1, &[100.0], 500.0),
            run("B", 1, &[60.0], 510.0),
            run("B", 2, &[80.0], 505.0),
            run("A", 2, &[100.0], 500.0),
            run("A", 3, &[100.0], 500.0),
        ];
        let diff = diff(&runs, "A", "B");
        assert_eq!(diff.rounds, 2);
        let (key, link) = &diff.sources[0];
        assert_eq!(*key, None);
        let p50 = link.p50_ms.expect("p50");
        assert_eq!((p50.min, p50.median, p50.max), (-40.0, -30.0, -20.0));
        assert_eq!(diff.memory_end_mb.map(|s| s.median), Some(7.5));
        assert!(render_diff(&diff, "A", "B").contains("-30 ms (-40 to -20)"));
    }
}
