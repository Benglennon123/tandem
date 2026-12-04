//! Tier 2 of the quick benchmark: the gap check, a few model runs.
//!
//! Four fixed tasks, one run each, tandem only, on the runner's default model. Three are
//! where tandem costs most against browser-use, one is where it is even, to catch a
//! regression. The report sets the run against two kept results in `bench/baselines/gap/`:
//! browser-use on the same tasks, measured once per pinned version, and tandem's last
//! accepted run. See `bench/docs/methodology.md`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::harness::{BROWSER_USE, Harness};
use super::report;
use super::results::{Results, TaskRun};
use crate::error::AgentbenchError;

/// The gap check's tasks.
pub const TASKS: [&str; 4] = [
    "ui-random-ids",
    "spa-virtual",
    "chore-bulk",
    "form-combobox",
];

/// What the reference and the accepted run are called in the report.
pub const NOW: &str = "tandem";
/// tandem's last accepted gap run.
pub const ACCEPTED: &str = "tandem accepted";
/// browser-use's reference run.
pub const REFERENCE: &str = "browser-use";

/// Which side of the check a run is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// tandem, compared with the two kept files.
    Tandem,
    /// browser-use, measured once to make the reference.
    Reference,
}

impl Side {
    /// The harness it runs.
    pub fn harness(self) -> Harness {
        match self {
            Self::Tandem => Harness::Tandem,
            Self::Reference => Harness::BrowserUse,
        }
    }
}

/// The folder the kept files live in.
pub fn dir(root: &Path) -> PathBuf {
    root.join("bench/baselines/gap")
}

/// The reference file.
pub fn reference_file(root: &Path) -> PathBuf {
    dir(root).join("browser-use.json")
}

/// tandem's accepted file.
pub fn accepted_file(root: &Path) -> PathBuf {
    dir(root).join("tandem.json")
}

/// Reads a kept results file. A missing file is `None`.
pub fn read(path: &Path) -> Result<Option<Results>, AgentbenchError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(AgentbenchError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| AgentbenchError::Runner(format!("cannot parse {}: {e}", path.display())))
}

/// Keeps a results file, minified as the baselines are.
pub fn keep(path: &Path, results: &Results) -> Result<(), AgentbenchError> {
    let io = |source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let text = serde_json::to_string(results)
        .map_err(|e| AgentbenchError::Runner(format!("cannot encode results: {e}")))?;
    std::fs::write(path, super::redact::paths(&text) + "\n").map_err(io)
}

/// What the check will do, printed before it starts. `last` is the last run of the
/// same side, for the expected cost and time.
pub fn plan(side: Side, last: Option<&Results>) -> String {
    let runs = TASKS.len();
    let mut out = format!(
        "gap check: {} tasks x 1 run on {} = {runs} model runs, plus one short call for the driver's baseline.",
        runs,
        side.harness().name()
    );
    if let Some(last) = last {
        let usd: f64 = last.runs.iter().map(cost).sum();
        let secs: u64 = last.runs.iter().map(|r| r.wall_ms).sum::<u64>() / 1000;
        let _ = write!(
            out,
            " The last one cost ${usd:.2} and took {}m {:02}s.",
            secs / 60,
            secs % 60
        );
    }
    out
}

/// Warnings about the kept files: missing, on another model, or on another version.
pub fn warnings(
    now: &Results,
    accepted: Option<&Results>,
    reference: Option<&Results>,
) -> Vec<String> {
    let mut out = Vec::new();
    match reference {
        None => out.push(
            "no browser-use reference. Measure it once with: just bench-gap --reference".to_owned(),
        ),
        Some(r) => {
            let version = r.harnesses.first().map(|h| h.version.as_str());
            if version != Some(BROWSER_USE) {
                out.push(format!(
                    "the reference ran browser-use {}, and the runner pins {BROWSER_USE}. Re-measure it with: just bench-gap --reference",
                    version.unwrap_or("unknown")
                ));
            }
            if r.model != now.model {
                out.push(format!(
                    "the reference ran on {}, this run on {}",
                    r.model, now.model
                ));
            }
        }
    }
    match accepted {
        None => out.push(
            "no accepted tandem run yet. Keep this one with: just bench-gap --accept".to_owned(),
        ),
        Some(a) if a.model != now.model => {
            out.push(format!(
                "the accepted run is on {}, this run on {}",
                a.model, now.model
            ));
        }
        Some(_) => {}
    }
    out
}

/// The report: dollars and turns per task first, then where the money went.
pub fn markdown(now: &Results, accepted: Option<&Results>, reference: Option<&Results>) -> String {
    let sides: Vec<(&str, &Results)> = [
        (NOW, Some(now)),
        (ACCEPTED, accepted),
        (REFERENCE, reference),
    ]
    .into_iter()
    .filter_map(|(name, r)| r.map(|r| (name, r)))
    .collect();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# Gap check {}\n\n- Model: `{}`\n- Build: `{}`",
        now.started, now.model, now.build
    );
    if let Some(a) = accepted {
        let _ = writeln!(out, "- Accepted: `{}` at {}", a.build, a.started);
    }
    if let Some(r) = reference {
        let version = r
            .harnesses
            .first()
            .map_or("unknown", |h| h.version.as_str());
        let _ = writeln!(out, "- Reference: browser-use `{version}` at {}", r.started);
    }

    let header: Vec<&str> = sides.iter().map(|(name, _)| *name).collect();
    let _ = writeln!(
        out,
        "\n## Dollars per task\n\nEach cell is the run's cost, its turns, and whether it passed.\n\n| Task | {} | vs accepted | vs browser-use |\n|---|{}---|---|",
        header.join(" | "),
        "---|".repeat(header.len())
    );
    let mut totals = vec![0.0; sides.len()];
    for task in TASKS {
        let cells: Vec<Option<&TaskRun>> = sides.iter().map(|(_, r)| run_of(r, task)).collect();
        for (total, run) in totals.iter_mut().zip(&cells) {
            *total += run.map_or(0.0, cost);
        }
        let shown: Vec<String> = cells
            .iter()
            .map(|r| r.map_or("-".to_owned(), cell))
            .collect();
        let now_usd = cells[0].map(cost);
        let against = |name: &str| {
            let at = sides.iter().position(|(n, _)| *n == name)?;
            Some(compare(now_usd?, cells[at].map(cost)?))
        };
        let _ = writeln!(
            out,
            "| `{task}` | {} | {} | {} |",
            shown.join(" | "),
            against(ACCEPTED).unwrap_or_else(|| "-".to_owned()),
            against(REFERENCE).unwrap_or_else(|| "-".to_owned()),
        );
    }
    let shown: Vec<String> = totals.iter().map(|t| format!("${t:.3}")).collect();
    let against = |name: &str| {
        let at = sides.iter().position(|(n, _)| *n == name)?;
        Some(compare(totals[0], totals[at]))
    };
    let _ = writeln!(
        out,
        "| total | {} | {} | {} |",
        shown.join(" | "),
        against(ACCEPTED).unwrap_or_else(|| "-".to_owned()),
        against(REFERENCE).unwrap_or_else(|| "-".to_owned()),
    );

    let mut merged = now.clone();
    merged.runs = sides
        .iter()
        .flat_map(|(name, r)| {
            r.runs.iter().map(|run| TaskRun {
                harness: (*name).to_owned(),
                ..run.clone()
            })
        })
        .collect();
    out.push_str(&report::money_sections(&merged, &header));
    out
}

/// The run of `task` in a results file.
fn run_of<'a>(results: &'a Results, task: &str) -> Option<&'a TaskRun> {
    results
        .runs
        .iter()
        .find(|r| r.task == task && r.skipped.is_none())
}

/// A run's cost: the driver's, else the one priced from its tokens.
fn cost(run: &TaskRun) -> f64 {
    if run.cost_usd > 0.0 {
        run.cost_usd
    } else {
        run.cost_split.as_ref().map_or(0.0, |c| c.total())
    }
}

fn cell(run: &TaskRun) -> String {
    let verdict = if run.passed { "pass" } else { "FAIL" };
    format!("${:.3}, {} turns, {verdict}", cost(run), run.steps)
}

/// `now` against `then`: a ratio when it is far off, a percent when close.
fn compare(now: f64, then: f64) -> String {
    if then <= 0.0 {
        return "-".to_owned();
    }
    let ratio = now / then;
    if (0.5..=2.0).contains(&ratio) {
        format!("{:+.0}%", (ratio - 1.0) * 100.0)
    } else {
        format!("{ratio:.1}x")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::results::HarnessInfo;

    fn results(harness: &str, version: &str, usd: &[f64]) -> Results {
        Results {
            schema: crate::run::results::SCHEMA,
            started: "20261129T000000Z".to_owned(),
            model: "claude-sonnet-5-5".to_owned(),
            driver: "claude-code 2".to_owned(),
            build: "abc".to_owned(),
            machine: "macos aarch64".to_owned(),
            harnesses: vec![HarnessInfo {
                name: harness.to_owned(),
                version: version.to_owned(),
            }],
            base_context: None,
            stopped: None,
            protocol: None,
            runs: TASKS
                .iter()
                .zip(usd)
                .map(|(task, usd)| TaskRun {
                    task: (*task).to_owned(),
                    harness: harness.to_owned(),
                    cost_usd: *usd,
                    passed: true,
                    steps: 4,
                    wall_ms: 30_000,
                    ..TaskRun::default()
                })
                .collect(),
            by_harness: Default::default(),
            by_tag: Default::default(),
        }
    }

    #[test]
    fn the_report_sets_tandem_against_both_kept_runs() {
        let now = results("tandem", "1", &[0.20, 0.10, 0.30, 0.05]);
        let accepted = results("tandem", "1", &[0.20, 0.12, 0.30, 0.05]);
        let reference = results("browser-use", BROWSER_USE, &[0.08, 0.05, 0.15, 0.05]);
        let text = markdown(&now, Some(&accepted), Some(&reference));
        assert!(
            text.contains("| `ui-random-ids` | $0.200, 4 turns, pass |"),
            "{text}"
        );
        assert!(text.contains("| `spa-virtual` | $0.100, 4 turns, pass | $0.120, 4 turns, pass | $0.050, 4 turns, pass | -17% | +100% |"), "{text}");
        assert!(text.contains("| `ui-random-ids` | $0.200, 4 turns, pass | $0.200, 4 turns, pass | $0.080, 4 turns, pass | +0% | 2.5x |"), "{text}");
        assert!(
            text.contains("| total | $0.650 | $0.670 | $0.330 |"),
            "{text}"
        );
        assert!(text.contains("## Cost split"), "{text}");
        assert!(warnings(&now, Some(&accepted), Some(&reference)).is_empty());
    }

    #[test]
    fn missing_or_stale_kept_runs_are_named() {
        let now = results("tandem", "1", &[0.2; 4]);
        let old = results("browser-use", "browser-use==0.1", &[0.1; 4]);
        let w = warnings(&now, None, Some(&old));
        assert!(w.iter().any(|w| w.contains("--accept")), "{w:?}");
        assert!(w.iter().any(|w| w.contains("Re-measure")), "{w:?}");
        assert!(markdown(&now, None, None).contains("| total | $0.800 | - | - |"));
    }

    #[test]
    fn the_plan_counts_the_runs_and_the_last_cost() {
        let last = results("tandem", "1", &[0.25; 4]);
        let text = plan(Side::Tandem, Some(&last));
        assert!(text.contains("= 4 model runs"), "{text}");
        assert!(text.contains("cost $1.00 and took 2m 00s"), "{text}");
    }
}
