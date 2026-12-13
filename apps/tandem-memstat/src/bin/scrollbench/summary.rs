//! Scores each run from its frames and prints the median and range over runs.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use crate::frames::{self, Smoothness};
use crate::run::RunResult;

/// The phases that move, which get scored. `idle` gives the browser's own rate.
const MOVING: [&str; 2] = ["script", "smooth"];

/// One run, scored.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunScore {
    /// The browser's name.
    pub(crate) browser: String,
    /// Which run.
    pub(crate) run: usize,
    /// The rate the browser drew at with nothing moving, in Hz.
    pub(crate) draws_hz: Option<f64>,
    /// Every page's frames together, by phase.
    pub(crate) phases: BTreeMap<String, Smoothness>,
    /// Each page on its own, by host and phase.
    pub(crate) pages: BTreeMap<String, BTreeMap<String, Smoothness>>,
}

/// The display's refresh interval in ms: `given` Hz, or the fastest rate any
/// browser drew at when idle, to the nearest Hz. A browser cannot draw faster
/// than the display, so the fastest is the display's.
pub(crate) fn display_ms(runs: &[RunResult], given: Option<f64>) -> Option<f64> {
    let hz = given.or_else(|| {
        runs.iter()
            .filter_map(|r| own_interval(r).map(frames::hz))
            .map(f64::round)
            .max_by(f64::total_cmp)
    })?;
    (hz > 0.0).then(|| 1000.0 / hz)
}

/// Scores `run` against a display refreshing every `display_ms`.
pub(crate) fn score(run: &RunResult, display_ms: f64) -> RunScore {
    let own = own_interval(run).unwrap_or(display_ms);
    let mut phases = BTreeMap::new();
    let mut pages = BTreeMap::new();
    for phase in MOVING {
        let mut pooled = Vec::new();
        for page in &run.pages {
            let Some(text) = page.phases.get(phase) else {
                continue;
            };
            let gaps = frames::gaps(&frames::parse(text));
            if let Some(s) = frames::smoothness(&gaps, display_ms, own) {
                pages
                    .entry(short_host(&page.host))
                    .or_insert_with(BTreeMap::new)
                    .insert(phase.to_owned(), s);
            }
            pooled.extend(gaps);
        }
        if let Some(s) = frames::smoothness(&pooled, display_ms, own) {
            phases.insert(phase.to_owned(), s);
        }
    }
    RunScore {
        browser: run.browser.clone(),
        run: run.run,
        draws_hz: own_interval(run).map(frames::hz),
        phases,
        pages,
    }
}

/// The median idle frame interval over every page of `run`, in ms.
fn own_interval(run: &RunResult) -> Option<f64> {
    let idle: Vec<_> = run
        .pages
        .iter()
        .filter_map(|p| p.phases.get("idle"))
        .flat_map(|t| frames::parse(t))
        .collect();
    frames::median_interval(&idle)
}

/// `wiki.localhost:8080` as `wiki`.
fn short_host(host: &str) -> String {
    host.split(['.', ':']).next().unwrap_or(host).to_owned()
}

/// The table of medians and ranges over runs, one block per browser, then each
/// page's smooth scroll.
pub(crate) fn render(scores: &[RunScore], browsers: &[String], display_ms: f64) -> String {
    let mut out = String::new();
    let runs = browsers
        .iter()
        .map(|b| scores.iter().filter(|s| &s.browser == b).count())
        .max()
        .unwrap_or(0);
    let _ = writeln!(
        out,
        "\nScrolling on a {:.0} Hz display, median of {runs} runs (smallest to largest)\n",
        frames::hz(display_ms)
    );
    let _ = writeln!(
        out,
        "{:<14} {:<7} {:>9} {:>18} {:>18} {:>16} {:>18} {:>18}",
        "browser",
        "phase",
        "draws at",
        "new frames/s",
        "missed",
        "hitches/s",
        "p99 gap",
        "worst gap"
    );
    for browser in browsers {
        let mine: Vec<&RunScore> = scores.iter().filter(|s| &s.browser == browser).collect();
        if mine.is_empty() {
            let _ = writeln!(out, "{browser:<14} no run finished");
            continue;
        }
        let rate = spread(mine.iter().filter_map(|s| s.draws_hz).collect());
        for (i, phase) in MOVING.iter().enumerate() {
            let pick = |f: fn(&Smoothness) -> f64| {
                spread(
                    mine.iter()
                        .filter_map(|s| s.phases.get(*phase).map(f))
                        .collect(),
                )
            };
            let name = if i == 0 { browser.as_str() } else { "" };
            let hz = if i == 0 {
                cell(rate, " Hz", 0)
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "{name:<14} {phase:<7} {hz:>9} {:>18} {:>18} {:>16} {:>18} {:>18}",
                cell(pick(|s| s.fps), "", 0),
                cell(pick(|s| s.missed_pct), "%", 1),
                cell(pick(|s| s.hitches_per_sec), "", 1),
                cell(pick(|s| s.p99_gap_ms), " ms", 1),
                cell(pick(|s| s.worst_gap_ms), " ms", 0),
            );
        }
    }
    render_pages(&mut out, scores, browsers);
    out
}

/// Each page's smooth scroll, missed refreshes by browser.
fn render_pages(out: &mut String, scores: &[RunScore], browsers: &[String]) {
    let mut hosts: Vec<&String> = scores.iter().flat_map(|s| s.pages.keys()).collect();
    hosts.sort();
    hosts.dedup();
    if hosts.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "\nMissed refreshes in the smooth scroll, by page, median of runs\n"
    );
    let _ = write!(out, "{:<10}", "page");
    for browser in browsers {
        let _ = write!(out, " {browser:>14}");
    }
    let _ = writeln!(out);
    for host in hosts {
        let _ = write!(out, "{host:<10}");
        for browser in browsers {
            let values = scores
                .iter()
                .filter(|s| &s.browser == browser)
                .filter_map(|s| s.pages.get(host)?.get("smooth").map(|p| p.missed_pct))
                .collect();
            let text = frames::median(values).map_or("-".to_owned(), |m| format!("{m:.1}%"));
            let _ = write!(out, " {text:>14}");
        }
        let _ = writeln!(out);
    }
}

/// The median, smallest and largest of `values`.
fn spread(values: Vec<f64>) -> Option<(f64, f64, f64)> {
    let lo = values.iter().copied().min_by(f64::total_cmp)?;
    let hi = values.iter().copied().max_by(f64::total_cmp)?;
    Some((frames::median(values)?, lo, hi))
}

/// `median unit (lo-hi)`, or `-`.
fn cell(value: Option<(f64, f64, f64)>, unit: &str, places: usize) -> String {
    match value {
        None => "-".to_owned(),
        Some((m, lo, hi)) if (hi - lo).abs() < f64::EPSILON => format!("{m:.places$}{unit}"),
        Some((m, lo, hi)) => format!("{m:.places$}{unit} ({lo:.places$}-{hi:.places$})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::PageFrames;

    fn frames_of(n: usize, ms: u32, moved: bool) -> String {
        let one = if moved {
            ms.to_string()
        } else {
            format!("-{ms}")
        };
        vec![one; n].join(",")
    }

    fn run(browser: &str, idle_ms: u32) -> RunResult {
        let mut phases = BTreeMap::new();
        phases.insert("idle".to_owned(), frames_of(120, idle_ms, false));
        phases.insert("script".to_owned(), frames_of(300, idle_ms, true));
        phases.insert("smooth".to_owned(), frames_of(200, idle_ms, true));
        RunResult {
            browser: browser.into(),
            version: "1".into(),
            run: 1,
            pages: vec![PageFrames {
                host: "wiki.localhost:9".into(),
                phases,
                done: true,
            }],
            missing: Vec::new(),
        }
    }

    #[test]
    fn the_display_is_the_fastest_browser_unless_given() -> anyhow::Result<()> {
        let runs = [run("zen", 1667), run("tandem", 833)];
        let ms = display_ms(&runs, None).ok_or_else(|| anyhow::anyhow!("no display"))?;
        assert!((frames::hz(ms) - 120.0).abs() < 1e-9);
        let given = display_ms(&runs, Some(60.0)).ok_or_else(|| anyhow::anyhow!("no display"))?;
        assert!((frames::hz(given) - 60.0).abs() < 1e-9);
        assert!(display_ms(&[], None).is_none());
        Ok(())
    }

    #[test]
    fn a_sixty_hz_browser_misses_half_of_a_120_hz_display() {
        let display = 1000.0 / 120.0;
        let slow = score(&run("zen", 1667), display);
        let fast = score(&run("tandem", 833), display);
        let missed = |s: &RunScore| s.phases["smooth"].missed_pct;
        assert!((missed(&slow) - 50.0).abs() < 0.5);
        assert!(missed(&fast) < 0.5);
        assert!(slow.draws_hz.is_some_and(|hz| (hz - 60.0).abs() < 0.1));
        assert!(slow.pages["wiki"].contains_key("script"));
        let text = render(&[slow, fast], &["tandem".into(), "zen".into()], display);
        assert!(text.contains("120 Hz display"));
        assert!(text.contains("50.0%"));
        assert!(text.contains("wiki"));
    }

    #[test]
    fn cells_show_the_range_only_when_runs_differ() {
        assert_eq!(cell(Some((2.0, 2.0, 2.0)), "%", 1), "2.0%");
        assert_eq!(cell(Some((2.0, 1.0, 3.0)), " ms", 0), "2 ms (1-3)");
        assert_eq!(cell(None, "", 0), "-");
    }
}
