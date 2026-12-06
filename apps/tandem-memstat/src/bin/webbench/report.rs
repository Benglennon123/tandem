//! The summary of a benchmark: for each benchmark and browser, the median score over
//! valid runs, the spread, and the gap to Chrome. Written as JSON and as a short
//! markdown report.

use std::fmt::Write as _;

use serde::Serialize;

use crate::run::RunResult;
use crate::suite::Bench;

/// One benchmark in one browser, over its runs.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub(crate) struct Line {
    /// The benchmark.
    pub(crate) bench: Bench,
    /// The contender's name.
    pub(crate) browser: String,
    /// Runs with a score, visible and focused throughout.
    pub(crate) valid: usize,
    /// Runs in all.
    pub(crate) runs: usize,
    /// The median of the valid runs' scores.
    pub(crate) median: Option<f64>,
    /// The lowest valid score.
    pub(crate) min: Option<f64>,
    /// The highest valid score.
    pub(crate) max: Option<f64>,
    /// `(max - min) / median`, in percent.
    pub(crate) spread_pct: Option<f64>,
    /// The median against the baseline browser's median, in percent. Positive is
    /// faster. `None` for the baseline itself.
    pub(crate) vs_baseline_pct: Option<f64>,
}

/// Whether a run counts: it scored, and its page was visible and focused throughout.
pub(crate) fn valid(run: &RunResult) -> bool {
    run.score.is_some() && run.error.is_none() && run.visible_throughout
}

/// Sums up `runs`, with each browser's median against `baseline`'s.
pub(crate) fn summarize(runs: &[RunResult], browsers: &[String], baseline: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for bench in Bench::ALL {
        let base = median_of(runs, bench, baseline);
        for browser in browsers {
            let mine: Vec<&RunResult> = runs
                .iter()
                .filter(|r| r.bench == bench && &r.browser == browser)
                .collect();
            if mine.is_empty() {
                continue;
            }
            let mut scores: Vec<f64> = mine
                .iter()
                .filter(|r| valid(r))
                .filter_map(|r| r.score)
                .collect();
            scores.sort_by(f64::total_cmp);
            let median = median(&scores);
            let (min, max) = (scores.first().copied(), scores.last().copied());
            let spread_pct = match (min, max, median) {
                (Some(lo), Some(hi), Some(m)) => Some((hi - lo) / m * 100.0),
                _ => None,
            };
            let vs_baseline_pct = match (median, base) {
                (Some(m), Some(b)) if browser != baseline => Some((m / b - 1.0) * 100.0),
                _ => None,
            };
            lines.push(Line {
                bench,
                browser: browser.clone(),
                valid: scores.len(),
                runs: mine.len(),
                median,
                min,
                max,
                spread_pct,
                vs_baseline_pct,
            });
        }
    }
    lines
}

fn median_of(runs: &[RunResult], bench: Bench, browser: &str) -> Option<f64> {
    let mut scores: Vec<f64> = runs
        .iter()
        .filter(|r| r.bench == bench && r.browser == browser && valid(r))
        .filter_map(|r| r.score)
        .collect();
    scores.sort_by(f64::total_cmp);
    median(&scores)
}

/// The median of sorted `scores`.
fn median(scores: &[f64]) -> Option<f64> {
    let n = scores.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(scores[n / 2]),
        _ => Some((scores[n / 2 - 1] + scores[n / 2]) / 2.0),
    }
}

/// What the markdown report says about the run as a whole.
pub(crate) struct Header<'a> {
    /// The date, such as `2026-12-05`.
    pub(crate) date: &'a str,
    /// The Mac, in one line.
    pub(crate) machine: &'a str,
    /// Each browser and its version.
    pub(crate) versions: &'a [(String, String)],
    /// Runs per benchmark per browser.
    pub(crate) runs: usize,
    /// A check of the automation, whose numbers do not count.
    pub(crate) check: bool,
    /// Warnings about the conditions, such as load on the Mac.
    pub(crate) warnings: &'a [String],
}

/// The markdown report.
pub(crate) fn markdown(header: &Header<'_>, lines: &[Line], baseline: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Web benchmarks, {}\n", header.date);
    if header.check {
        let _ = writeln!(
            out,
            "**A check of the automation, hidden and shortened. These numbers are not valid.**\n"
        );
    }
    let _ = writeln!(
        out,
        "{}. {} runs of each benchmark in each browser, taking turns, each on a fresh profile.\n",
        header.machine, header.runs
    );
    for (browser, version) in header.versions {
        let _ = writeln!(out, "- {browser}: {version}");
    }
    for warning in header.warnings {
        let _ = writeln!(out, "- Warning: {warning}");
    }
    let _ = writeln!(
        out,
        "\nScores are the median of valid runs, higher is better. Spread is (max - min) / median. \
         The last column is against {baseline}.\n"
    );
    let _ = writeln!(
        out,
        "| Benchmark | Browser | Median | Min | Max | Spread | vs {baseline} | Valid runs |"
    );
    let _ = writeln!(out, "|---|---|--:|--:|--:|--:|--:|--:|");
    for line in lines {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {}/{} |",
            line.bench.title(),
            line.browser,
            number(line.median),
            number(line.min),
            number(line.max),
            percent(line.spread_pct, false),
            percent(line.vs_baseline_pct, true),
            line.valid,
            line.runs,
        );
    }
    out
}

fn number(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"))
}

fn percent(value: Option<f64>, signed: bool) -> String {
    match value {
        None => "-".to_owned(),
        Some(v) if signed => format!("{v:+.1}%"),
        Some(v) => format!("{v:.1}%"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn run(browser: &str, bench: Bench, score: Option<f64>, visible: bool) -> RunResult {
        RunResult {
            browser: browser.into(),
            bench,
            run: 1,
            version: "Chrome/158".into(),
            score,
            page: Value::Null,
            window: Value::Null,
            visible_throughout: visible,
            seconds: 1.0,
            error: None,
        }
    }

    #[test]
    fn the_median_and_spread_come_from_valid_runs_only() {
        let runs = vec![
            run("chrome", Bench::Speedometer, Some(30.0), true),
            run("chrome", Bench::Speedometer, Some(32.0), true),
            run("chrome", Bench::Speedometer, Some(31.0), true),
            run("tandem", Bench::Speedometer, Some(29.0), true),
            run("tandem", Bench::Speedometer, Some(33.0), true),
            // Hidden part of the way, so throttled: left out.
            run("tandem", Bench::Speedometer, Some(10.0), false),
            run("tandem", Bench::Speedometer, None, true),
        ];
        let browsers = ["tandem".to_owned(), "chrome".to_owned()];
        let lines = summarize(&runs, &browsers, "chrome");
        assert_eq!(lines.len(), 2);
        let tandem = &lines[0];
        assert_eq!((tandem.valid, tandem.runs), (2, 4));
        assert_eq!(tandem.median, Some(31.0));
        assert_eq!((tandem.min, tandem.max), (Some(29.0), Some(33.0)));
        let spread = tandem.spread_pct.unwrap_or_default();
        assert!((spread - 4.0 / 31.0 * 100.0).abs() < 1e-9);
        assert_eq!(tandem.vs_baseline_pct, Some(0.0));
        let chrome = &lines[1];
        assert_eq!(chrome.median, Some(31.0));
        assert_eq!(chrome.vs_baseline_pct, None);
    }

    #[test]
    fn a_slower_browser_is_negative_against_the_baseline() {
        let runs = vec![
            run("chrome", Bench::Jetstream, Some(400.0), true),
            run("tandem", Bench::Jetstream, Some(380.0), true),
        ];
        let lines = summarize(&runs, &["tandem".into(), "chrome".into()], "chrome");
        let gap = lines[0].vs_baseline_pct.unwrap_or_default();
        assert!((gap + 5.0).abs() < 1e-9, "{gap}");
    }

    #[test]
    fn the_report_marks_a_check_and_shows_each_line() {
        let runs = vec![run("chrome", Bench::Motionmark, Some(1500.0), true)];
        let lines = summarize(&runs, &["chrome".into()], "chrome");
        let header = Header {
            date: "2026-12-05",
            machine: "Mac16,8",
            versions: &[("chrome".into(), "Chrome/158".into())],
            runs: 1,
            check: true,
            warnings: &["busy".into()],
        };
        let text = markdown(&header, &lines, "chrome");
        assert!(text.contains("not valid"));
        assert!(text.contains("Warning: busy"));
        assert!(
            text.contains(
                "| MotionMark 1.3 | chrome | 1500.00 | 1500.00 | 1500.00 | 0.0% | - | 1/1 |"
            ),
            "{text}"
        );
    }

    #[test]
    fn an_even_count_takes_the_middle_two() {
        assert_eq!(median(&[1.0, 2.0, 4.0, 9.0]), Some(3.0));
        assert_eq!(median(&[]), None);
    }
}
