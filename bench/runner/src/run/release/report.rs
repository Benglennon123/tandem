//! A release run's report, in Markdown: the claims it supports, word for word, then the
//! figures behind them.

use std::fmt::Write as _;

use super::analysis::{Analysis, Comparison, Verdict, analyse};
use super::protocol::Protocol;
use super::{PROTOCOL, display_name};
use crate::run::results::Results;

/// The report for `results`, judged by the protocol it ran under.
pub fn markdown(results: &Results, protocol: &Protocol, raw: &str) -> String {
    let a = analyse(results, protocol);
    let mut s = String::new();
    let level = pct(protocol.level());
    let _ = writeln!(s, "# Release benchmark {}\n", results.started);
    let _ = writeln!(
        s,
        "Run under `bench/{PROTOCOL}` version {}, fixed before the run. Read `bench/docs/release.md` for the method.\n",
        protocol.version
    );
    let _ = writeln!(s, "- Model: `{}`", results.model);
    let _ = writeln!(s, "- Driver: {}", results.driver);
    let _ = writeln!(s, "- Build: `{}`", results.build);
    let _ = writeln!(s, "- Machine: {}", results.machine);
    let versions: Vec<String> = results
        .harnesses
        .iter()
        .map(|h| format!("{} `{}`", h.name, h.version))
        .collect();
    let _ = writeln!(s, "- Harnesses: {}", versions.join(", "));
    let _ = writeln!(
        s,
        "- Runs: {} of {} planned. {} tasks, {} runs each, shuffled from seed {}",
        a.done,
        a.planned,
        protocol.tasks.len(),
        protocol.runs,
        protocol.seed
    );
    let _ = writeln!(s, "- Raw results: `{raw}`\n");

    claims(&mut s, results, protocol, &a, &level);
    comparisons(&mut s, protocol, &a, &level);
    harnesses(&mut s, &a);
    per_task(&mut s, protocol, &a);
    s
}

fn claims(s: &mut String, results: &Results, protocol: &Protocol, a: &Analysis, level: &str) {
    let _ = writeln!(s, "## Claims\n");
    if a.done < a.planned {
        let _ = writeln!(
            s,
            "None. The run is incomplete, {} of {} runs. Finish it with `just bench-release --resume <this file>`.\n",
            a.done, a.planned
        );
        return;
    }
    if results.build.ends_with("-dirty") {
        let _ = writeln!(
            s,
            "None. The build had uncommitted changes, so no one can rebuild what was measured.\n"
        );
        return;
    }
    let subject = display_name(&protocol.subject);
    let mut any = false;
    for c in &a.comparisons {
        if c.verdict != Verdict::Cheaper {
            continue;
        }
        any = true;
        let r = c.cost_ratio;
        let _ = writeln!(
            s,
            "- {subject} costs {} per task than {} ({level} interval: {} to {}), at a pass rate no more than {} points lower. {} tasks, {} runs each, on {}.",
            ratio_words(r.estimate),
            display_name(&c.other),
            ratio_words(r.high),
            ratio_words(r.low),
            (protocol.pass_margin * 100.0).round(),
            c.tasks,
            protocol.runs,
            results.model,
        );
    }
    for c in a
        .comparisons
        .iter()
        .filter(|c| c.verdict != Verdict::Cheaper)
    {
        let why = match c.verdict {
            Verdict::Costlier => "It costs more",
            _ if !c.pass_no_worse => "Its pass rate is not shown to be no worse",
            _ => "Its interval includes no difference",
        };
        let _ = writeln!(
            s,
            "- Not supported: {subject} against {}. {why}.",
            display_name(&c.other)
        );
    }
    if !any {
        let _ = writeln!(s, "\nNo cost claim holds on this run.");
    }
    let _ = writeln!(
        s,
        "\nQuote a claim as written, with its interval and the model. Every claim above holds together at a {} error rate.\n",
        pct(protocol.alpha)
    );
}

fn comparisons(s: &mut String, protocol: &Protocol, a: &Analysis, level: &str) {
    let subject = display_name(&protocol.subject);
    let _ = writeln!(s, "## Cost per task\n");
    let _ = writeln!(
        s,
        "{subject}'s mean cost on a task over the other's, as a geometric mean over tasks, with {level} intervals.\n"
    );
    let _ = writeln!(
        s,
        "| Against | Tasks | {subject} / other | Interval | Tasks cheaper | Pass rate change | Interval | Verdict |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|---|---|");
    for c in &a.comparisons {
        let _ = writeln!(
            s,
            "| {} | {} | {:.3} | {:.3} to {:.3} | {}/{} | {} | {} to {} | {} |",
            display_name(&c.other),
            c.tasks,
            c.cost_ratio.estimate,
            c.cost_ratio.low,
            c.cost_ratio.high,
            c.cheaper_tasks,
            c.tasks,
            signed_points(c.pass_diff.estimate),
            signed_points(c.pass_diff.low),
            signed_points(c.pass_diff.high),
            verdict(c),
        );
    }
    for c in a.comparisons.iter().filter(|c| !c.dropped.is_empty()) {
        let _ = writeln!(
            s,
            "\nLeft out of cost against {}, with no cost recorded on one side: {}.",
            display_name(&c.other),
            c.dropped.join(", ")
        );
    }

    let _ = writeln!(s, "\n## Holdout tasks\n");
    let _ = writeln!(
        s,
        "The `{}` tasks were never used to tune {subject}. If a saving is real it should show here too. Too few tasks for a claim, so these are {} intervals, for reading only.\n",
        protocol.holdout_tag,
        pct(1.0 - protocol.alpha)
    );
    let _ = writeln!(
        s,
        "| Against | Tasks | {subject} / other | Interval | Carries over |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|");
    for c in &a.comparisons {
        let Some(h) = c.holdout else { continue };
        let carries = if h.high < 1.0 {
            "yes"
        } else if h.low > 1.0 {
            "no, it costs more"
        } else {
            "not shown"
        };
        let _ = writeln!(
            s,
            "| {} | {} | {:.3} | {:.3} to {:.3} | {carries} |",
            display_name(&c.other),
            c.holdout_tasks,
            h.estimate,
            h.low,
            h.high
        );
    }
    let _ = writeln!(s);
}

fn verdict(c: &Comparison) -> &'static str {
    match c.verdict {
        Verdict::Cheaper => "cheaper",
        Verdict::Costlier => "costlier",
        Verdict::Unclear => "not shown",
    }
}

fn harnesses(s: &mut String, a: &Analysis) {
    let _ = writeln!(s, "## Runs by harness\n");
    let _ = writeln!(
        s,
        "Noise is the median over tasks of how much one task's cost varies from run to run, as a coefficient of variation.\n"
    );
    let _ = writeln!(s, "| Harness | Runs | Passed | No cost recorded | Noise |");
    let _ = writeln!(s, "|---|---|---|---|---|");
    for (name, h) in &a.harnesses {
        let noise = h.noise.map_or_else(|| "n/a".to_owned(), pct);
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {noise} |",
            display_name(name),
            h.runs,
            h.passed,
            h.uncosted
        );
    }
    let _ = writeln!(s);
}

fn per_task(s: &mut String, protocol: &Protocol, a: &Analysis) {
    let _ = writeln!(s, "## Mean cost by task\n");
    let names: Vec<&String> = protocol.harnesses.iter().collect();
    let head: Vec<&str> = names.iter().map(|n| display_name(n)).collect();
    let _ = writeln!(s, "| Task | {} |", head.join(" | "));
    let _ = writeln!(s, "|---|{}", "---|".repeat(names.len()));
    for task in &protocol.tasks {
        let cells: Vec<String> = names
            .iter()
            .map(|h| {
                a.task_cost
                    .get(h.as_str())
                    .and_then(|t| t.get(task))
                    .map_or_else(|| "n/a".to_owned(), |c| format!("${c:.3}"))
            })
            .collect();
        let _ = writeln!(s, "| `{task}` | {} |", cells.join(" | "));
    }
}

/// A share as a percentage, with one decimal only when it needs one: `98.3%`, `5%`.
fn pct(x: f64) -> String {
    let p = (x * 1000.0).round() / 10.0;
    if p.fract() == 0.0 {
        format!("{p:.0}%")
    } else {
        format!("{p:.1}%")
    }
}

/// A cost ratio in words: 0.8 is `20% less`, 1.1 is `10% more`.
fn ratio_words(r: f64) -> String {
    if r <= 1.0 {
        format!("{:.0}% less", (1.0 - r) * 100.0)
    } else {
        format!("{:.0}% more", (r - 1.0) * 100.0)
    }
}

/// A difference of shares in points, signed: `-3.3 pts`.
fn signed_points(d: f64) -> String {
    format!("{:+.1} pts", d * 100.0)
}

#[cfg(test)]
mod tests {
    use super::super::analysis::tests::{protocol, results};
    use super::*;

    #[test]
    fn a_complete_clean_run_states_its_claim() {
        let p = protocol();
        let md = markdown(&results(&p, 0.8, "abc"), &p, "x.json");
        assert!(
            md.contains("- tandem costs 20% less per task than Playwright MCP"),
            "{md}"
        );
        assert!(md.contains("95% interval"), "{md}");
        assert!(md.contains("| `t0` | $"), "{md}");
    }

    #[test]
    fn an_incomplete_run_states_none() {
        let p = protocol();
        let mut r = results(&p, 0.8, "abc");
        r.runs.truncate(10);
        let md = markdown(&r, &p, "x.json");
        assert!(
            md.contains("None. The run is incomplete, 10 of 72 runs."),
            "{md}"
        );
        assert!(!md.contains("costs 20% less"), "{md}");
    }

    #[test]
    fn words_for_ratios_and_shares() {
        assert_eq!(ratio_words(0.77), "23% less");
        assert_eq!(ratio_words(1.1), "10% more");
        assert_eq!(pct(1.0 - 0.05 / 3.0), "98.3%");
        assert_eq!(pct(0.95), "95%");
        assert_eq!(signed_points(-0.033), "-3.3 pts");
    }

    #[test]
    fn no_difference_is_not_supported() {
        let p = protocol();
        let md = markdown(&results(&p, 1.0, "abc"), &p, "x.json");
        assert!(
            md.contains(
                "Not supported: tandem against Playwright MCP. Its interval includes no difference"
            ),
            "{md}"
        );
    }
}
