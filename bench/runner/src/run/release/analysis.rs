//! Judges a release run against its protocol: the subject's cost per task against each
//! other harness, with intervals, and whether its pass rate is no worse.
//!
//! The rules, fixed before any run:
//!
//! - A run counts if its harness and task are in the protocol, its repeat is within
//!   `runs`, and it was not skipped. Usage limit stops are never stored, so never count.
//! - Every counted run counts for pass rate. A failed run is a fail, whatever failed.
//! - Cost uses the runs with a cost above zero. A run with none recorded is left out of
//!   cost and counted in `uncosted`, so a reader sees how many.
//! - Cost is compared per task, as the ratio of the two sides' mean cost, then averaged
//!   over tasks on the log scale: a geometric mean, so each task weighs the same and a
//!   2x saving and a 2x loss cancel.
//! - Each interval is a two-level bootstrap at the protocol's level, which splits alpha
//!   over the comparisons.
//! - A claim needs a complete run on a clean build: every planned run done.

use std::collections::{BTreeMap, BTreeSet};

use super::protocol::Protocol;
use super::stats::{self, Interval, Pair};
use crate::run::results::{Results, TaskRun};

/// What a comparison shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The subject costs less, and its pass rate is no worse.
    Cheaper,
    /// The subject costs more.
    Costlier,
    /// Neither is shown.
    Unclear,
}

/// The subject against one other harness.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// The other harness.
    pub other: String,
    /// Tasks with a costed run on both sides.
    pub tasks: usize,
    /// Tasks left out of cost, with no costed run on one side.
    pub dropped: Vec<String>,
    /// The subject's cost over the other's: a geometric mean over tasks.
    pub cost_ratio: Interval,
    /// Tasks where the subject's mean cost was lower.
    pub cheaper_tasks: usize,
    /// The subject's pass rate less the other's, as a share of runs.
    pub pass_diff: Interval,
    /// Whether the pass rate is shown no worse, within the protocol's margin.
    pub pass_no_worse: bool,
    /// What it shows.
    pub verdict: Verdict,
    /// The cost ratio on the holdout tasks only, at 1 - alpha. For reading, not a claim.
    pub holdout: Option<Interval>,
    /// Holdout tasks in it.
    pub holdout_tasks: usize,
}

/// A harness's runs, in short.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HarnessRuns {
    /// Counted runs.
    pub runs: usize,
    /// Of them, passed.
    pub passed: usize,
    /// Of them, with no cost recorded.
    pub uncosted: usize,
    /// The median over tasks of the runs' coefficient of variation in cost: how much
    /// the same task costs from run to run.
    pub noise: Option<f64>,
}

/// The whole judgement.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// Runs the protocol plans.
    pub planned: usize,
    /// Of them, done.
    pub done: usize,
    /// Whether claims may be made: complete, on a clean build.
    pub claims_allowed: bool,
    /// Per harness.
    pub harnesses: BTreeMap<String, HarnessRuns>,
    /// One per other harness, in the protocol's order.
    pub comparisons: Vec<Comparison>,
    /// Each harness's mean cost per task, for the per-task table.
    pub task_cost: BTreeMap<String, BTreeMap<String, f64>>,
}

/// One harness's counted runs, by task.
type ByTask<'a> = BTreeMap<&'a str, Vec<&'a TaskRun>>;

/// Judges `results` by `protocol`.
pub fn analyse(results: &Results, protocol: &Protocol) -> Analysis {
    let tasks: BTreeSet<&str> = protocol.tasks.iter().map(String::as_str).collect();
    let mut runs: BTreeMap<&str, ByTask<'_>> = BTreeMap::new();
    let mut holdout: BTreeSet<&str> = BTreeSet::new();
    for run in &results.runs {
        let counts = protocol.harnesses.contains(&run.harness)
            && tasks.contains(run.task.as_str())
            && (1..=protocol.runs).contains(&run.attempt)
            && run.phase.is_none()
            && run.skipped.is_none();
        if !counts {
            continue;
        }
        if run.tags.contains(&protocol.holdout_tag) {
            holdout.insert(&run.task);
        }
        runs.entry(&run.harness)
            .or_default()
            .entry(&run.task)
            .or_default()
            .push(run);
    }

    let planned = protocol.tasks.len() * protocol.harnesses.len() * protocol.runs as usize;
    let done: usize = runs.values().flat_map(BTreeMap::values).map(Vec::len).sum();
    let claims_allowed = done >= planned && !results.build.ends_with("-dirty");
    let empty = ByTask::new();
    let subject = runs.get(protocol.subject.as_str()).unwrap_or(&empty);
    let comparisons = protocol
        .others()
        .enumerate()
        .map(|(i, other)| {
            let seed = protocol.seed.wrapping_add(i as u64 + 1);
            compare(
                subject,
                runs.get(other).unwrap_or(&empty),
                other,
                &holdout,
                protocol,
                seed,
                claims_allowed,
            )
        })
        .collect();

    let harnesses = runs
        .iter()
        .map(|(h, by_task)| ((*h).to_owned(), summarise(by_task)))
        .collect();
    let task_cost = runs
        .iter()
        .map(|(h, by_task)| {
            let costs = by_task
                .iter()
                .filter_map(|(t, r)| {
                    let c = costs(r);
                    (!c.is_empty()).then(|| ((*t).to_owned(), stats::mean(&c)))
                })
                .collect();
            ((*h).to_owned(), costs)
        })
        .collect();
    Analysis {
        planned,
        done,
        claims_allowed,
        harnesses,
        comparisons,
        task_cost,
    }
}

fn costs(runs: &[&TaskRun]) -> Vec<f64> {
    runs.iter()
        .map(|r| r.cost_usd)
        .filter(|c| *c > 0.0)
        .collect()
}

fn passes(runs: &[&TaskRun]) -> Vec<f64> {
    runs.iter()
        .map(|r| if r.passed { 1.0 } else { 0.0 })
        .collect()
}

fn compare(
    subject: &ByTask<'_>,
    other: &ByTask<'_>,
    name: &str,
    holdout: &BTreeSet<&str>,
    protocol: &Protocol,
    seed: u64,
    claims_allowed: bool,
) -> Comparison {
    let level = protocol.level();
    let mut cost = Vec::new();
    let mut cost_holdout = Vec::new();
    let mut pass = Vec::new();
    let mut dropped = Vec::new();
    for (task, s_runs) in subject {
        let Some(o_runs) = other.get(task) else {
            dropped.push((*task).to_owned());
            continue;
        };
        pass.push(Pair {
            subject: passes(s_runs),
            other: passes(o_runs),
        });
        let pair = Pair {
            subject: costs(s_runs),
            other: costs(o_runs),
        };
        if pair.subject.is_empty() || pair.other.is_empty() {
            dropped.push((*task).to_owned());
            continue;
        }
        if holdout.contains(task) {
            cost_holdout.push(pair.clone());
        }
        cost.push(pair);
    }
    let cheaper_tasks = cost
        .iter()
        .filter(|p| stats::mean(&p.subject) < stats::mean(&p.other))
        .count();
    let cost_ratio =
        stats::bootstrap(&cost, stats::log_ratio, protocol.resamples, level, seed).map(f64::exp);
    let pass_diff = stats::bootstrap(
        &pass,
        stats::difference,
        protocol.resamples,
        level,
        seed ^ 0x5A5A,
    );
    let holdout_ratio = (!cost_holdout.is_empty()).then(|| {
        stats::bootstrap(
            &cost_holdout,
            stats::log_ratio,
            protocol.resamples,
            1.0 - protocol.alpha,
            seed ^ 0xA5A5,
        )
        .map(f64::exp)
    });
    let pass_no_worse = !pass.is_empty() && pass_diff.low > -protocol.pass_margin;
    let verdict = if !claims_allowed || cost.is_empty() {
        Verdict::Unclear
    } else if cost_ratio.high < 1.0 && pass_no_worse {
        Verdict::Cheaper
    } else if cost_ratio.low > 1.0 {
        Verdict::Costlier
    } else {
        Verdict::Unclear
    };
    Comparison {
        other: name.to_owned(),
        tasks: cost.len(),
        dropped,
        cost_ratio,
        cheaper_tasks,
        pass_diff,
        pass_no_worse,
        verdict,
        holdout: holdout_ratio,
        holdout_tasks: cost_holdout.len(),
    }
}

fn summarise(by_task: &ByTask<'_>) -> HarnessRuns {
    let all: Vec<&TaskRun> = by_task.values().flatten().copied().collect();
    let mut cvs: Vec<f64> = by_task
        .values()
        .filter_map(|r| {
            let c = costs(r);
            (c.len() >= 2).then(|| {
                let m = stats::mean(&c);
                let var = c.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (c.len() - 1) as f64;
                var.sqrt() / m
            })
        })
        .collect();
    cvs.sort_by(f64::total_cmp);
    HarnessRuns {
        runs: all.len(),
        passed: all.iter().filter(|r| r.passed).count(),
        uncosted: all.iter().filter(|r| r.cost_usd <= 0.0).count(),
        noise: (!cvs.is_empty()).then(|| cvs[(cvs.len() - 1) / 2]),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn protocol() -> Protocol {
        Protocol {
            version: 1,
            model: "m".to_owned(),
            subject: "tandem".to_owned(),
            harnesses: vec!["tandem".to_owned(), "playwright".to_owned()],
            tasks: (0..12).map(|i| format!("t{i}")).collect(),
            holdout_tag: "holdout".to_owned(),
            runs: 3,
            seed: 1,
            alpha: 0.05,
            pass_margin: 0.05,
            resamples: 2000,
        }
    }

    /// Results where tandem costs `ratio` of playwright on every task, with some noise.
    pub(crate) fn results(p: &Protocol, ratio: f64, build: &str) -> Results {
        let mut runs = Vec::new();
        for (i, task) in p.tasks.iter().enumerate() {
            for attempt in 1..=p.runs {
                let base = 0.03 + 0.005 * (i % 4) as f64;
                let wobble = 1.0 + 0.05 * f64::from(attempt % 3) - 0.05;
                for (harness, k) in [("tandem", ratio), ("playwright", 1.0)] {
                    runs.push(TaskRun {
                        task: task.clone(),
                        tags: if i < 3 {
                            vec!["holdout".to_owned()]
                        } else {
                            vec![]
                        },
                        harness: harness.to_owned(),
                        attempt,
                        passed: true,
                        cost_usd: base * k * wobble,
                        ..TaskRun::default()
                    });
                }
            }
        }
        Results {
            schema: crate::run::results::SCHEMA,
            started: "20261130T000000Z".to_owned(),
            model: "m".to_owned(),
            driver: "d".to_owned(),
            build: build.to_owned(),
            machine: "x".to_owned(),
            harnesses: vec![],
            base_context: None,
            stopped: None,
            protocol: Some(p.clone()),
            runs,
            by_harness: BTreeMap::new(),
            by_tag: BTreeMap::new(),
        }
    }

    #[test]
    fn a_clear_saving_is_a_claim() {
        let p = protocol();
        let a = analyse(&results(&p, 0.8, "abc"), &p);
        assert_eq!((a.planned, a.done), (72, 72));
        let c = &a.comparisons[0];
        assert_eq!(c.verdict, Verdict::Cheaper, "{c:?}");
        assert!((c.cost_ratio.estimate - 0.8).abs() < 0.01);
        assert_eq!((c.cheaper_tasks, c.holdout_tasks), (12, 3));
        assert_eq!(a.harnesses["tandem"].noise.map(|n| n > 0.0), Some(true));
    }

    #[test]
    fn equal_cost_is_no_claim() {
        let p = protocol();
        let a = analyse(&results(&p, 1.0, "abc"), &p);
        assert_eq!(a.comparisons[0].verdict, Verdict::Unclear);
    }

    #[test]
    fn a_dirty_or_incomplete_run_makes_no_claim() {
        let p = protocol();
        let a = analyse(&results(&p, 0.5, "abc-dirty"), &p);
        assert!(!a.claims_allowed);
        assert_eq!(a.comparisons[0].verdict, Verdict::Unclear);
        let mut r = results(&p, 0.5, "abc");
        r.runs.pop();
        let a = analyse(&r, &p);
        assert_eq!(a.comparisons[0].verdict, Verdict::Unclear);
    }

    #[test]
    fn failing_more_blocks_a_cost_claim() {
        let p = protocol();
        let mut r = results(&p, 0.5, "abc");
        for run in r.runs.iter_mut().filter(|r| r.harness == "tandem") {
            run.passed = run.attempt != 1;
        }
        let c = &analyse(&r, &p).comparisons[0];
        assert!(!c.pass_no_worse);
        assert_eq!(c.verdict, Verdict::Unclear);
    }

    #[test]
    fn uncosted_runs_are_counted_and_left_out_of_cost() {
        let p = protocol();
        let mut r = results(&p, 0.8, "abc");
        for run in r
            .runs
            .iter_mut()
            .filter(|r| r.harness == "playwright" && r.task == "t5")
        {
            run.cost_usd = 0.0;
        }
        let a = analyse(&r, &p);
        assert_eq!(a.harnesses["playwright"].uncosted, 3);
        assert_eq!(a.comparisons[0].dropped, vec!["t5".to_owned()]);
        assert_eq!(a.comparisons[0].tasks, 11);
    }
}
