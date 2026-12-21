//! Medians across runs, and the table that compares browsers at each mark.

use std::fmt::Write as _;

use serde::Serialize;
use tandem_memory::{Role, format::megabytes};

use crate::browser::Browser;
use crate::run::RunResult;
use crate::schedule::Mark;

/// The roles the table breaks out.
const ROLES: [Role; 4] = [Role::Browser, Role::Renderer, Role::Gpu, Role::Utility];

/// One browser's results across its runs. Sizes are in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Summary {
    /// The browser's name.
    pub(crate) browser: String,
    /// Its version.
    pub(crate) version: String,
    /// A variant's switches.
    pub(crate) switches: Option<String>,
    /// Runs that finished.
    pub(crate) runs: usize,
    /// The total at each mark of the schedule.
    pub(crate) marks: Vec<MarkSummary>,
    /// Median of each run's highest total.
    pub(crate) peak: u64,
    /// Median renderer count at the end.
    pub(crate) renderers: u64,
    /// Median footprint of each role at the end.
    pub(crate) roles: Vec<(Role, u64)>,
    /// The page viewport the fixture pages reported, in CSS pixels.
    pub(crate) viewport: Option<(u32, u32)>,
}

/// One mark across runs. Sizes are in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct MarkSummary {
    /// Where in the schedule.
    #[serde(flatten)]
    pub(crate) mark: Mark,
    /// The median over runs.
    pub(crate) median: u64,
    /// The lowest run.
    pub(crate) min: u64,
    /// The highest run.
    pub(crate) max: u64,
}

/// The median. The mean of the middle two for an even count, zero for none.
pub(crate) fn median(values: &[u64]) -> u64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    match n {
        0 => 0,
        _ if n % 2 == 1 => sorted[n / 2],
        _ => sorted[n / 2 - 1] / 2 + sorted[n / 2] / 2,
    }
}

/// One summary per browser with a finished run, in the order given.
pub(crate) fn summarize(browsers: &[Browser], results: &[RunResult]) -> Vec<Summary> {
    browsers
        .iter()
        .filter_map(|b| {
            let runs: Vec<&RunResult> = results.iter().filter(|r| r.browser == b.name).collect();
            let first = runs.first()?;
            let each =
                |f: &dyn Fn(&RunResult) -> u64| -> Vec<u64> { runs.iter().map(|r| f(r)).collect() };
            let marks = first
                .marks
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let totals = each(&|r| r.marks.get(i).map_or(0, |m| m.total));
                    MarkSummary {
                        mark: m.mark.clone(),
                        median: median(&totals),
                        min: totals.iter().copied().min().unwrap_or(0),
                        max: totals.iter().copied().max().unwrap_or(0),
                    }
                })
                .collect();
            Some(Summary {
                browser: b.name.clone(),
                version: b.version.clone(),
                switches: b.switches.clone().map(|s| {
                    std::iter::once(s)
                        .chain(b.env.iter().cloned())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
                runs: runs.len(),
                marks,
                peak: median(&each(&RunResult::peak)),
                renderers: median(&each(&|r| r.last.role(Role::Renderer).count as u64)),
                roles: ROLES
                    .iter()
                    .map(|&role| (role, median(&each(&|r| r.last.role(role).footprint))))
                    .collect(),
                viewport: runs.iter().find_map(|r| r.viewport),
            })
        })
        .collect()
}

/// The comparison table: medians at each mark, then each browser next to the
/// first, then the range over runs.
pub(crate) fn table(summaries: &[Summary]) -> String {
    let mut out = String::new();
    let labels: Vec<&str> = summaries.first().map_or(Vec::new(), |s| {
        s.marks.iter().map(|m| m.mark.label.as_str()).collect()
    });
    let _ = write!(out, "{:<10} {:>14} {:>4}", "browser", "version", "runs");
    for label in &labels {
        let _ = write!(out, " {label:>11}");
    }
    let _ = write!(out, " {:>11} {:>5}", "peak", "rend");
    for role in ROLES {
        let _ = write!(out, " {:>11}", role.label());
    }
    let _ = writeln!(out);
    for s in summaries {
        let _ = write!(out, "{:<10} {:>14} {:>4}", s.browser, s.version, s.runs);
        for m in &s.marks {
            let _ = write!(out, " {:>11}", megabytes(m.median));
        }
        let _ = write!(out, " {:>11} {:>5}", megabytes(s.peak), s.renderers);
        for (_, bytes) in &s.roles {
            let _ = write!(out, " {:>11}", megabytes(*bytes));
        }
        let _ = writeln!(out);
    }
    if let Some((base, rest)) = summaries.split_first() {
        for s in rest {
            let diffs: Vec<String> = s
                .marks
                .iter()
                .zip(&base.marks)
                .map(|(m, b)| format!("{} {}", m.mark.label, relative(m.median, b.median)))
                .collect();
            let _ = writeln!(
                out,
                "{} vs {}: {}",
                s.browser,
                base.browser,
                diffs.join(", ")
            );
        }
    }
    for s in summaries {
        let ranges: Vec<String> = s
            .marks
            .iter()
            .map(|m| {
                format!(
                    "{} {} - {}",
                    m.mark.label,
                    megabytes(m.min),
                    megabytes(m.max)
                )
            })
            .collect();
        let _ = writeln!(out, "{} range: {}", s.browser, ranges.join(", "));
    }
    let viewports: Vec<String> = summaries
        .iter()
        .filter_map(|s| s.viewport.map(|(w, h)| format!("{} {w}x{h}", s.browser)))
        .collect();
    if !viewports.is_empty() {
        let _ = writeln!(out, "page viewport: {}", viewports.join(", "));
    }
    if let Some(note) = uneven_viewports(summaries) {
        let _ = writeln!(out, "{note}");
    }
    for s in summaries {
        if let Some(switches) = &s.switches {
            let shown = if switches.is_empty() {
                "(none)"
            } else {
                switches
            };
            let _ = writeln!(out, "{}: {shown}", s.browser);
        }
    }
    out
}

/// A warning when some browser leaves pages 5% more or less area than another,
/// since a smaller page paints less and so holds less memory.
fn uneven_viewports(summaries: &[Summary]) -> Option<String> {
    let areas: Vec<u64> = summaries
        .iter()
        .filter_map(|s| s.viewport.map(|(w, h)| u64::from(w) * u64::from(h)))
        .collect();
    let (min, max) = (areas.iter().min()?, areas.iter().max()?);
    (*max * 100 > *min * 105).then(|| {
        "warning: page viewports differ by more than 5%, so pages paint different areas. Say so next to the numbers.".to_owned()
    })
}

/// `value` next to `base`, in megabytes and percent.
fn relative(value: u64, base: u64) -> String {
    if base == 0 {
        return "?".into();
    }
    #[allow(clippy::cast_precision_loss)] // Sizes far below 2^52 bytes.
    let (pct, mb) = (
        (value as f64 / base as f64 - 1.0) * 100.0,
        (value as f64 - base as f64) / f64::from(1 << 20),
    );
    format!("{mb:+.0} MB {pct:+.0}%")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::{Measured, Sample};
    use tandem_memory::{MemoryReport, ProcessSample, Usage};

    /// A run measured `totals` megabytes at marks `10 tabs` and `idle`.
    fn result(browser: &str, run: usize, totals: [u64; 2]) -> RunResult {
        let mark = |label: &str, secs| Mark {
            label: label.to_owned(),
            tabs: 10,
            secs,
        };
        RunResult {
            browser: browser.to_owned(),
            run,
            marks: vec![
                Measured {
                    mark: mark("10 tabs", 60),
                    total: totals[0] << 20,
                },
                Measured {
                    mark: mark("idle", 600),
                    total: totals[1] << 20,
                },
            ],
            samples: totals
                .iter()
                .enumerate()
                .map(|(i, &total)| Sample {
                    secs: i as u64 * 5,
                    total: total << 20,
                    renderers: 1,
                    browser: 0,
                    renderer: 0,
                    gpu: 0,
                    utility: 0,
                    largest_renderer: 0,
                })
                .collect(),
            viewport: Some((1280, if browser == "chrome" { 700 } else { 740 })),
            visible_pages: None,
            sites: Vec::new(),
            last: MemoryReport {
                root: 1,
                name: browser.to_owned(),
                processes: vec![ProcessSample {
                    pid: 1,
                    parent: 0,
                    name: browser.to_owned(),
                    role: Role::Browser,
                    service: None,
                    usage: Usage {
                        footprint: totals[1] << 20,
                        peak: totals[1] << 20,
                    },
                }],
            },
            day: None,
            reliefs: Vec::new(),
        }
    }

    fn browser(name: &str) -> Browser {
        Browser {
            name: name.to_owned(),
            kind: crate::browser::Kind::Chromium,
            app: "/x.app".into(),
            version: "1.0".to_owned(),
            switches: None,
            env: Vec::new(),
        }
    }

    #[test]
    fn medians() {
        assert_eq!(median(&[]), 0);
        assert_eq!(median(&[5, 1, 3]), 3);
        assert_eq!(median(&[4, 1, 3, 2]), 2);
    }

    #[test]
    fn summaries_take_medians_at_each_mark() {
        let results = vec![
            result("tandem", 1, [100, 80]),
            result("chrome", 1, [150, 140]),
            result("tandem", 2, [120, 90]),
            result("chrome", 2, [130, 124]),
            result("tandem", 3, [110, 70]),
        ];
        let browsers = [browser("tandem"), browser("chrome"), browser("brave")];
        let s = summarize(&browsers, &results);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].runs, 3);
        let at = |m: &MarkSummary| (m.median >> 20, m.min >> 20, m.max >> 20);
        assert_eq!(at(&s[0].marks[0]), (110, 100, 120));
        assert_eq!(at(&s[0].marks[1]), (80, 70, 90));
        assert_eq!(s[1].marks[0].median, 140 << 20);
        assert_eq!(s[0].peak, 110 << 20);
        assert_eq!(s[0].roles[0], (Role::Browser, 80 << 20));
        let table = table(&s);
        assert!(
            table
                .lines()
                .next()
                .is_some_and(|l| l.contains("10 tabs") && l.contains("idle"))
        );
        assert!(table.contains("chrome vs tandem: 10 tabs +30 MB +27%, idle +52 MB +65%"));
        assert!(table.contains("tandem range: 10 tabs"));
        assert!(table.contains("page viewport: tandem 1280x740, chrome 1280x700"));
        assert!(table.contains("warning: page viewports differ"));
    }

    #[test]
    fn variants_list_their_switches_under_the_table() {
        let mut lean = browser("lean");
        lean.switches = Some("--x".into());
        let mut base = browser("base");
        base.switches = Some(String::new());
        let results = vec![result("base", 1, [100, 100]), result("lean", 1, [90, 90])];
        let table = table(&summarize(&[base, lean], &results));
        assert!(table.contains("\nbase: (none)\nlean: --x\n"));
        assert!(table.contains("lean vs base: 10 tabs -10 MB -10%"));
    }
}
