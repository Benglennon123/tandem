//! A results file as a short Markdown summary, the form a baseline is kept in under
//! `bench/baselines/`.
//!
//! It gives the versions, the cost per task, the pass rate and medians by harness and by
//! area (a task's first tag), each task's passes per harness, the tasks where tandem does
//! worse than the best baseline, and where the money went, in [`money`].

mod money;

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::results::{Results, Summary, TaskRun};

/// The harness the others are compared with, when it ran.
const MEASURED: &str = "tandem";

/// How many percent more median cost than the cheapest baseline counts as a loss. Less
/// is within run to run noise. Tokens stand in for cost on a model without prices.
const COST_MARGIN: f64 = 10.0;

/// Renders the summary. `raw` names where the full results file is kept.
pub fn markdown(results: &Results, raw: &str) -> String {
    let harnesses: Vec<&str> = results.harnesses.iter().map(|h| h.name.as_str()).collect();
    let repeats = results.runs.iter().map(|r| r.attempt).max().unwrap_or(0);
    let mut out = String::new();
    let _ = writeln!(out, "# Baseline {}\n", results.started);
    let _ = writeln!(out, "- Model: `{}`", results.model);
    let _ = writeln!(out, "- Driver: {}", results.driver);
    let _ = writeln!(out, "- Build: `{}`", results.build);
    let _ = writeln!(out, "- Machine: {}", results.machine);
    let _ = writeln!(out, "- Runs per task: {repeats}");
    let _ = writeln!(out, "- Raw results: `{raw}`");
    if let Some(reason) = &results.stopped {
        let _ = writeln!(
            out,
            "- Stopped early after {} runs: {reason}",
            results.runs.len()
        );
    }
    out.push('\n');

    let _ = writeln!(out, "## Harnesses\n\n| Harness | Version |\n|---|---|");
    for h in &results.harnesses {
        let _ = writeln!(out, "| {} | `{}` |", h.name, h.version);
    }

    let _ = writeln!(
        out,
        "\n## By harness\n\n| Harness | Median $ per task | Passed | Pass rate | Skipped | Median tokens | Median steps | Median result bytes | Median wall time |\n|---|---|---|---|---|---|---|---|---|"
    );
    for name in &harnesses {
        let s = results.by_harness.get(*name).cloned().unwrap_or_default();
        let _ = writeln!(
            out,
            "| {name} | {} | {}/{} | {} | {} | {} | {} | {} | {} |",
            dollars(s.tokens.median_cost_usd),
            s.passed,
            s.runs,
            percent(&s),
            s.skipped,
            thousands(s.median_tokens),
            s.median_steps,
            thousands(s.median_snapshot_bytes),
            seconds(s.median_wall_ms)
        );
    }

    let areas: BTreeSet<&str> = results.runs.iter().filter_map(area).collect();
    let header = |title: &str, first: &str| {
        let mut h = format!("\n## {title}\n\n| {first} |");
        for name in &harnesses {
            let _ = write!(h, " {name} |");
        }
        let _ = write!(h, "\n|---|{}", "---|".repeat(harnesses.len()));
        h
    };
    let _ = writeln!(out, "{}", header("By area: passes and median cost", "Area"));
    for a in &areas {
        let _ = write!(out, "| {a} |");
        for name in &harnesses {
            let s = Summary::of(
                results
                    .runs
                    .iter()
                    .filter(|r| r.harness == *name && area(r) == Some(a)),
            );
            let _ = write!(out, " {} |", cell(&s));
        }
        let _ = writeln!(out);
    }

    let tasks: BTreeSet<&str> = results.runs.iter().map(|r| r.task.as_str()).collect();
    let _ = writeln!(out, "{}", header("By task: passes and median cost", "Task"));
    for t in &tasks {
        let _ = write!(out, "| `{t}` |");
        for name in &harnesses {
            let _ = write!(out, " {} |", cell(&task_summary(results, t, name)));
        }
        let _ = writeln!(out);
    }

    if harnesses.contains(&MEASURED) && harnesses.len() > 1 {
        let _ = writeln!(out, "\n## Where {MEASURED} loses\n");
        let losses: Vec<String> = tasks
            .iter()
            .filter_map(|t| loss(results, t, &harnesses))
            .collect();
        if losses.is_empty() {
            let _ = writeln!(
                out,
                "Nowhere: it passes as often as the best baseline on every task, for as few tokens."
            );
        } else {
            let _ = writeln!(
                out,
                "Fewer passes than the best baseline, or as many passes for over {COST_MARGIN}% more median cost.\n"
            );
            for line in losses {
                let _ = writeln!(out, "- {line}");
            }
        }
    }
    money::sections(&mut out, results, &harnesses);
    out
}

/// A task's area: its first tag.
/// The money sections alone for these harnesses: the cost split, the output split, and
/// the cost by call type and by API call inside `execute`.
pub fn money_sections(results: &Results, harnesses: &[&str]) -> String {
    let mut out = String::new();
    money::sections(&mut out, results, harnesses);
    out
}

fn area(run: &TaskRun) -> Option<&str> {
    run.tags.first().map(String::as_str)
}

fn task_summary(results: &Results, task: &str, harness: &str) -> Summary {
    Summary::of(
        results
            .runs
            .iter()
            .filter(|r| r.task == task && r.harness == harness),
    )
}

/// Why tandem loses on this task, or `None` when it does not.
fn loss(results: &Results, task: &str, harnesses: &[&str]) -> Option<String> {
    let mine = task_summary(results, task, MEASURED);
    if mine.runs == 0 {
        return None;
    }
    let others: Vec<(&str, Summary)> = harnesses
        .iter()
        .filter(|h| **h != MEASURED)
        .map(|h| (*h, task_summary(results, task, h)))
        .filter(|(_, s)| s.runs > 0)
        .collect();
    let (best, top) = others
        .iter()
        .max_by(|a, b| a.1.pass_rate.total_cmp(&b.1.pass_rate))?;
    if top.pass_rate > mine.pass_rate {
        return Some(format!(
            "`{task}`: passed {}/{}, {best} {}/{}.",
            mine.passed, mine.runs, top.passed, top.runs
        ));
    }
    let priced = mine.tokens.median_cost_usd > 0.0;
    let price = |s: &Summary| {
        if priced {
            s.tokens.median_cost_usd
        } else {
            s.median_tokens as f64
        }
    };
    let (cheap, low) = others
        .iter()
        .filter(|(_, s)| s.pass_rate >= mine.pass_rate && s.passed > 0)
        .min_by(|a, b| price(&a.1).total_cmp(&price(&b.1)))?;
    let show = |s: &Summary| {
        if priced {
            format!("{} median", dollars(s.tokens.median_cost_usd))
        } else {
            format!("{} median tokens", thousands(s.median_tokens))
        }
    };
    (price(low) * (100.0 + COST_MARGIN) < price(&mine) * 100.0)
        .then(|| format!("`{task}`: {}, {cheap} {}.", show(&mine), show(low)))
}

fn cell(s: &Summary) -> String {
    if s.runs == 0 {
        return if s.skipped > 0 { "skipped" } else { "" }.to_owned();
    }
    if s.tokens.median_cost_usd > 0.0 {
        return format!(
            "{}/{} · {}",
            s.passed,
            s.runs,
            dollars(s.tokens.median_cost_usd)
        );
    }
    format!("{}/{} · {}", s.passed, s.runs, thousands(s.median_tokens))
}

/// `0.04213` as `$0.042`.
fn dollars(usd: f64) -> String {
    format!("${usd:.3}")
}

fn percent(s: &Summary) -> String {
    format!("{:.0}%", s.pass_rate * 100.0)
}

/// `62155` as `62.2k`, and small numbers as they are.
fn thousands(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
}

fn seconds(ms: u64) -> String {
    format!("{:.1} s", ms as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::results::HarnessInfo;

    fn run(harness: &str, task: &str, passed: bool, tokens: u64) -> TaskRun {
        TaskRun {
            harness: harness.to_owned(),
            task: task.to_owned(),
            tags: vec!["nav".to_owned(), "links".to_owned()],
            attempt: 1,
            passed,
            tokens_in: tokens,
            cost_usd: tokens as f64 / 100_000.0,
            ..TaskRun::default()
        }
    }

    fn results(runs: Vec<TaskRun>) -> Results {
        let mut r = Results {
            schema: crate::run::results::SCHEMA,
            base_context: None,
            started: "20261129T000000Z".to_owned(),
            model: "claude-opus-5-5".to_owned(),
            driver: "claude-code 2".to_owned(),
            build: "abc123".to_owned(),
            machine: "macos aarch64".to_owned(),
            stopped: None,
            protocol: None,
            harnesses: ["tandem", "playwright"]
                .map(|name| HarnessInfo {
                    name: name.to_owned(),
                    version: "1".to_owned(),
                })
                .to_vec(),
            runs,
            by_harness: Default::default(),
            by_tag: Default::default(),
        };
        r.summarise();
        r
    }

    #[test]
    fn names_tasks_tandem_fails_more_or_pays_more_for() {
        let r = results(vec![
            run("tandem", "nav-links", false, 10),
            run("playwright", "nav-links", true, 50),
            run("tandem", "nav-back", true, 9000),
            run("playwright", "nav-back", true, 2000),
            run("tandem", "nav-pagination", true, 100),
            run("playwright", "nav-pagination", true, 200),
        ]);
        let md = markdown(&r, "bench/baselines/x.json");
        assert!(md.contains("- `nav-links`: passed 0/1, playwright 1/1."));
        assert!(md.contains("- `nav-back`: $0.090 median, playwright $0.020 median."));
        assert!(!md.contains("- `nav-pagination`"));
        assert!(md.contains("| nav | 2/3 · $0.001 | 3/3 · $0.002 |"));
        assert!(md.contains("| tandem | $0.001 | 2/3 |"));
        assert!(md.contains("Raw results: `bench/baselines/x.json`"));
    }

    #[test]
    fn skipped_tasks_say_so() {
        let mut skipped = run("tandem", "human-tabs", false, 0);
        skipped.skipped = Some("no human channel".to_owned());
        let md = markdown(&results(vec![skipped]), "x");
        assert!(md.contains("| `human-tabs` | skipped |  |"));
        assert!(md.contains("Nowhere"));
    }

    #[test]
    fn unpriced_runs_compare_tokens() {
        let mut runs = vec![
            run("tandem", "nav-back", true, 9000),
            run("playwright", "nav-back", true, 2000),
        ];
        for r in &mut runs {
            r.cost_usd = 0.0;
        }
        let md = markdown(&results(runs), "x");
        assert!(md.contains("- `nav-back`: 9.0k median tokens, playwright 2.0k median tokens."));
        assert!(md.contains("| `nav-back` | 1/1 · 9.0k |"));
    }

    #[test]
    fn numbers_read_short() {
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(62155), "62.2k");
        assert_eq!(seconds(14257), "14.3 s");
    }
}
