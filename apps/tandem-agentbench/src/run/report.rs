//! A results file as a short Markdown summary, the form a baseline is kept in under
//! `docs/baselines/`.
//!
//! It gives the versions, the pass rate and medians by harness and by area (a task's first
//! tag), where each harness's money goes, each task's passes per harness, and the tasks
//! where a tandem profile does worse than the best baseline.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::cost::CostSplit;
use super::results::{Results, Summary, TaskRun, median_f64};

/// The harnesses the baselines are compared with: tandem's tool profiles.
fn measured(harness: &str) -> bool {
    harness == "tandem" || harness.starts_with("tandem-")
}

/// How many percent more median tokens than the cheapest baseline counts as a loss. Less
/// is within run to run noise.
const TOKEN_MARGIN: u64 = 10;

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
    let _ = writeln!(out, "- Raw results: `{raw}`\n");

    let _ = writeln!(out, "## Harnesses\n\n| Harness | Version |\n|---|---|");
    for h in &results.harnesses {
        let _ = writeln!(out, "| {} | `{}` |", h.name, h.version);
    }

    let _ = writeln!(
        out,
        "\n## By harness\n\n| Harness | Median cost | Passed | Pass rate | Skipped | Median tokens | Median steps | Median result bytes | Median wall time |\n|---|---|---|---|---|---|---|---|---|"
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

    money(&mut out, results, &harnesses);

    let areas: BTreeSet<&str> = results.runs.iter().filter_map(area).collect();
    let header = |title: &str, first: &str| {
        let mut h = format!("\n## {title}\n\n| {first} |");
        for name in &harnesses {
            let _ = write!(h, " {name} |");
        }
        let _ = write!(h, "\n|---|{}", "---|".repeat(harnesses.len()));
        h
    };
    let _ = writeln!(
        out,
        "{}",
        header("By area: passes, median tokens and median cost", "Area")
    );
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
    let _ = writeln!(
        out,
        "{}",
        header("By task: passes, median tokens and median cost", "Task")
    );
    for t in &tasks {
        let _ = write!(out, "| `{t}` |");
        for name in &harnesses {
            let _ = write!(out, " {} |", cell(&task_summary(results, t, name)));
        }
        let _ = writeln!(out);
    }

    let baselines: Vec<&str> = harnesses.iter().copied().filter(|h| !measured(h)).collect();
    for mine in harnesses.iter().copied().filter(|h| measured(h)) {
        if baselines.is_empty() {
            break;
        }
        let _ = writeln!(out, "\n## Where {mine} loses\n");
        let losses: Vec<String> = tasks
            .iter()
            .filter_map(|t| loss(results, t, mine, &baselines))
            .collect();
        if losses.is_empty() {
            let _ = writeln!(
                out,
                "Nowhere: it passes as often as the best baseline on every task, for as few tokens."
            );
        } else {
            let _ = writeln!(
                out,
                "Fewer passes than the best baseline, or as many passes for over {TOKEN_MARGIN}% more median tokens.\n"
            );
            for line in losses {
                let _ = writeln!(out, "- {line}");
            }
        }
    }
    out
}

/// A task's area: its first tag.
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

/// Where each harness's money goes: the median run's cost, the median of each kind of
/// token's cost, and each kind's share of everything the harness spent. The parts'
/// medians need not add up to the median cost.
fn money(out: &mut String, results: &Results, harnesses: &[&str]) {
    let _ = writeln!(
        out,
        "\n## Where the money goes\n\nMedian cost per task run, then the median and the share of total spend for each kind of token. Cache reads cost a twentieth of fresh input.\n\n| Harness | Median cost | Fresh input | Cache read | Cache write | Output |\n|---|---|---|---|---|---|"
    );
    for name in harnesses {
        let splits: Vec<CostSplit> = results
            .runs
            .iter()
            .filter(|r| r.harness == *name && r.skipped.is_none())
            .filter_map(|r| r.cost_split)
            .collect();
        let s = results.by_harness.get(*name).cloned().unwrap_or_default();
        let total = s.tokens.cost_split.total();
        let part = |f: fn(&CostSplit) -> f64| {
            let share = if total > 0.0 {
                f(&s.tokens.cost_split) / total * 100.0
            } else {
                0.0
            };
            format!(
                "{} · {share:.0}%",
                dollars(median_f64(splits.iter().map(f).collect()))
            )
        };
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} | {} | {} |",
            dollars(s.tokens.median_cost_usd),
            part(|c| c.fresh),
            part(|c| c.cache_read),
            part(|c| c.cache_write),
            part(|c| c.output),
        );
    }
}

/// Why `measured` loses on this task to a baseline, or `None` when it does not.
fn loss(results: &Results, task: &str, measured: &str, baselines: &[&str]) -> Option<String> {
    let mine = task_summary(results, task, measured);
    if mine.runs == 0 {
        return None;
    }
    let others: Vec<(&str, Summary)> = baselines
        .iter()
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
    let (cheap, low) = others
        .iter()
        .filter(|(_, s)| s.pass_rate >= mine.pass_rate && s.passed > 0)
        .min_by_key(|(_, s)| s.median_tokens)?;
    (low.median_tokens * (100 + TOKEN_MARGIN) < mine.median_tokens * 100).then(|| {
        format!(
            "`{task}`: {} median tokens ({}), {cheap} {} ({}).",
            thousands(mine.median_tokens),
            dollars(mine.tokens.median_cost_usd),
            thousands(low.median_tokens),
            dollars(low.tokens.median_cost_usd)
        )
    })
}

fn cell(s: &Summary) -> String {
    if s.runs == 0 {
        return if s.skipped > 0 { "skipped" } else { "" }.to_owned();
    }
    format!(
        "{}/{} · {} · {}",
        s.passed,
        s.runs,
        thousands(s.median_tokens),
        dollars(s.tokens.median_cost_usd)
    )
}

/// `0.2134` as `$0.213`.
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
        let md = markdown(&r, "docs/baselines/x.json");
        assert!(md.contains("- `nav-links`: passed 0/1, playwright 1/1."));
        assert!(
            md.contains("- `nav-back`: 9.0k median tokens ($0.000), playwright 2.0k ($0.000).")
        );
        assert!(!md.contains("- `nav-pagination`"));
        assert!(md.contains("| nav | 2/3 · 100 · $0.000 | 3/3 · 200 · $0.000 |"));
        assert!(md.contains("Raw results: `docs/baselines/x.json`"));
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
    fn numbers_read_short() {
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(62155), "62.2k");
        assert_eq!(seconds(14257), "14.3 s");
        assert_eq!(dollars(0.2134), "$0.213");
    }

    #[test]
    fn money_splits_by_kind_and_each_profile_is_measured() {
        let mut runs = Vec::new();
        for (harness, tokens, read, output) in [
            ("tandem-code", 9000, 0.10, 0.30),
            ("playwright", 2000, 0.05, 0.10),
        ] {
            let mut r = run(harness, "nav-back", true, tokens);
            r.cost_usd = read + output;
            r.cost_split = Some(CostSplit {
                cache_read: read,
                output,
                ..CostSplit::default()
            });
            runs.push(r);
        }
        let mut r = results(runs);
        r.harnesses[0].name = "tandem-code".to_owned();
        let md = markdown(&r, "x");
        assert!(md.contains(
            "| tandem-code | $0.400 | $0.000 · 0% | $0.100 · 25% | $0.000 · 0% | $0.300 · 75% |"
        ));
        assert!(md.contains("## Where tandem-code loses"));
        assert!(
            md.contains("- `nav-back`: 9.0k median tokens ($0.400), playwright 2.0k ($0.150).")
        );
    }
}
