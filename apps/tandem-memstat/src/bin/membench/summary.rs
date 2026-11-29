//! Medians across runs, and the table that compares browsers.

use std::fmt::Write as _;

use serde::Serialize;
use tandem_memory::{Role, format::megabytes};

use crate::browser::Browser;
use crate::run::RunResult;

/// The roles the table breaks out.
const ROLES: [Role; 4] = [Role::Browser, Role::Renderer, Role::Gpu, Role::Utility];

/// One browser's results across its runs. Sizes are in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Summary {
    /// The browser's name.
    pub(crate) browser: String,
    /// Its version.
    pub(crate) version: String,
    /// The Chromium switches a tandem variant added.
    pub(crate) switches: Option<String>,
    /// Runs that finished.
    pub(crate) runs: usize,
    /// Median settled total.
    pub(crate) settled: u64,
    /// Lowest settled total.
    pub(crate) settled_min: u64,
    /// Highest settled total.
    pub(crate) settled_max: u64,
    /// Median of each run's peak.
    pub(crate) peak: u64,
    /// Median renderer count at the end.
    pub(crate) renderers: u64,
    /// Median footprint of each role in [`ROLES`] at the end.
    pub(crate) roles: Vec<(Role, u64)>,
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

/// One summary per browser that finished a run, in the order given.
pub(crate) fn summarize(browsers: &[Browser], results: &[RunResult]) -> Vec<Summary> {
    browsers
        .iter()
        .filter_map(|b| {
            let runs: Vec<&RunResult> = results.iter().filter(|r| r.browser == b.name).collect();
            if runs.is_empty() {
                return None;
            }
            let each =
                |f: &dyn Fn(&RunResult) -> u64| -> Vec<u64> { runs.iter().map(|r| f(r)).collect() };
            let settled = each(&RunResult::settled);
            Some(Summary {
                browser: b.name.clone(),
                version: b.version.clone(),
                switches: b.switches.clone(),
                runs: runs.len(),
                settled: median(&settled),
                settled_min: settled.iter().copied().min().unwrap_or(0),
                settled_max: settled.iter().copied().max().unwrap_or(0),
                peak: median(&each(&RunResult::peak)),
                renderers: median(&each(&|r| r.last.role(Role::Renderer).count as u64)),
                roles: ROLES
                    .iter()
                    .map(|&role| (role, median(&each(&|r| r.last.role(role).footprint))))
                    .collect(),
            })
        })
        .collect()
}

/// The comparison table. The first browser is the baseline for the last column.
pub(crate) fn table(summaries: &[Summary]) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{:<10} {:>14} {:>4} {:>11} {:>23} {:>11} {:>5}",
        "browser", "version", "runs", "settled", "range", "peak", "rend"
    );
    for role in ROLES {
        let _ = write!(out, " {:>11}", role.label());
    }
    let _ = writeln!(out, " {:>16}", "vs first");
    let base = summaries.first().map_or(0, |s| s.settled);
    for s in summaries {
        let range = format!(
            "{} - {}",
            megabytes(s.settled_min),
            megabytes(s.settled_max)
        );
        let _ = write!(
            out,
            "{:<10} {:>14} {:>4} {:>11} {:>23} {:>11} {:>5}",
            s.browser,
            s.version,
            s.runs,
            megabytes(s.settled),
            range,
            megabytes(s.peak),
            s.renderers
        );
        for (_, bytes) in &s.roles {
            let _ = write!(out, " {:>11}", megabytes(*bytes));
        }
        let _ = writeln!(out, " {:>16}", relative(s.settled, base));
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

/// `+120 MB +18%` or `-41 MB -7%` against `base`, blank for the baseline itself
/// or no base. Variants differ by little, so the megabytes show what the percent
/// rounds away.
fn relative(value: u64, base: u64) -> String {
    if base == 0 || value == base {
        return String::new();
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
    use crate::run::Sample;
    use tandem_memory::{MemoryReport, ProcessSample, Usage};

    fn result(browser: &str, run: usize, totals: &[u64]) -> RunResult {
        let last = *totals.last().unwrap_or(&0);
        RunResult {
            browser: browser.to_owned(),
            run,
            samples: totals
                .iter()
                .enumerate()
                .map(|(i, &total)| Sample {
                    secs: i as u64 * 5,
                    total: total << 20,
                    renderers: 1,
                })
                .collect(),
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
                        footprint: last << 20,
                        peak: last << 20,
                    },
                }],
            },
        }
    }

    fn browser(name: &str) -> Browser {
        Browser {
            name: name.to_owned(),
            kind: crate::browser::Kind::Chromium,
            app: "/x.app".into(),
            version: "1.0".to_owned(),
            switches: None,
        }
    }

    #[test]
    fn medians() {
        assert_eq!(median(&[]), 0);
        assert_eq!(median(&[5, 1, 3]), 3);
        assert_eq!(median(&[4, 1, 3, 2]), 2);
    }

    #[test]
    fn a_run_settles_on_its_last_three_samples() {
        let r = result("a", 1, &[900, 400, 500, 450]);
        assert_eq!(r.settled(), 450 << 20);
        assert_eq!(r.peak(), 900 << 20);
    }

    #[test]
    fn summaries_take_medians_and_compare_with_the_first() {
        let results = vec![
            result("tandem", 1, &[100]),
            result("chrome", 1, &[150]),
            result("tandem", 2, &[120]),
            result("chrome", 2, &[130]),
            result("tandem", 3, &[110]),
        ];
        let browsers = [browser("tandem"), browser("chrome"), browser("brave")];
        let s = summarize(&browsers, &results);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].runs, s[0].settled), (3, 110 << 20));
        assert_eq!((s[0].settled_min, s[0].settled_max), (100 << 20, 120 << 20));
        assert_eq!(s[1].settled, 140 << 20);
        assert_eq!(s[0].roles[0], (Role::Browser, 110 << 20));
        let table = table(&s);
        assert!(
            table
                .lines()
                .nth(2)
                .is_some_and(|l| l.ends_with("+30 MB +27%"))
        );
        assert!(
            table
                .lines()
                .nth(1)
                .is_some_and(|l| l.ends_with("                 "))
        );
    }

    #[test]
    fn variants_list_their_switches_under_the_table() {
        let mut lean = browser("lean");
        lean.switches = Some("--x".into());
        let mut base = browser("base");
        base.switches = Some(String::new());
        let results = vec![result("base", 1, &[100]), result("lean", 1, &[90])];
        let table = table(&summarize(&[base, lean], &results));
        assert!(table.contains("\nbase: (none)\nlean: --x\n"));
        assert!(table.contains("-10 MB -10%"));
    }
}
