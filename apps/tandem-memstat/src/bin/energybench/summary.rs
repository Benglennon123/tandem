//! Medians and ranges over runs, per scenario and browser, and the table people
//! read.

use std::fmt::Write as _;

use serde::Serialize;
use tandem_energy::Role;
use tandem_energy::window::Rate;

use crate::run::RunResult;

/// A median with the lowest and highest run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub(crate) struct Spread {
    /// The median over runs.
    pub(crate) median: f64,
    /// The lowest run.
    pub(crate) min: f64,
    /// The highest run.
    pub(crate) max: f64,
}

impl Spread {
    /// The spread of `values`. Zero for none.
    pub(crate) fn of(values: &[f64]) -> Spread {
        let mut v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
        if v.is_empty() {
            return Spread::default();
        }
        v.sort_by(f64::total_cmp);
        let mid = v.len() / 2;
        let median = if v.len().is_multiple_of(2) {
            f64::midpoint(v[mid - 1], v[mid])
        } else {
            v[mid]
        };
        Spread {
            median,
            min: v[0],
            max: v[v.len() - 1],
        }
    }
}

/// One role over runs.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RoleSpread {
    /// The role.
    pub(crate) role: Role,
    /// Milliwatts.
    pub(crate) milliwatts: Spread,
    /// CPU, percent of one core.
    pub(crate) cpu_percent: Spread,
    /// Interrupt wakeups per second.
    pub(crate) wakeups_per_sec: Spread,
}

/// One browser in one scenario, over runs.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Summary {
    /// The scenario.
    pub(crate) scenario: String,
    /// The browser.
    pub(crate) browser: String,
    /// Runs that finished.
    pub(crate) runs: usize,
    /// The whole tree, milliwatts.
    pub(crate) milliwatts: Spread,
    /// The whole tree, CPU percent of one core.
    pub(crate) cpu_percent: Spread,
    /// The whole tree, interrupt wakeups per second.
    pub(crate) wakeups_per_sec: Spread,
    /// The whole tree, package idle wakeups per second.
    pub(crate) idle_wakeups_per_sec: Spread,
    /// Each role that ran.
    pub(crate) roles: Vec<RoleSpread>,
    /// What the front page last said, in each run.
    pub(crate) front: Vec<Option<String>>,
    /// The scrolling page's frame rate, in each run that reported one.
    pub(crate) fps: Vec<u32>,
    /// Pages visible at the end, in each run.
    pub(crate) visible_pages: Vec<usize>,
}

/// Summaries for every scenario and browser that has runs, in the order given.
pub(crate) fn summarize(
    scenarios: &[&str],
    browsers: &[String],
    runs: &[RunResult],
) -> Vec<Summary> {
    let mut out = Vec::new();
    for scenario in scenarios {
        for browser in browsers {
            let of: Vec<&RunResult> = runs
                .iter()
                .filter(|r| r.scenario == *scenario && r.browser == *browser)
                .collect();
            if of.is_empty() {
                continue;
            }
            let spread = |f: &dyn Fn(&Rate) -> f64| {
                Spread::of(&of.iter().map(|r| f(&r.total)).collect::<Vec<_>>())
            };
            let roles = Role::ALL
                .iter()
                .filter(|role| of.iter().any(|r| r.roles.iter().any(|x| x.role == **role)))
                .map(|&role| {
                    let each = |f: &dyn Fn(&Rate) -> f64| {
                        Spread::of(&of.iter().map(|r| f(&r.role(role))).collect::<Vec<_>>())
                    };
                    RoleSpread {
                        role,
                        milliwatts: each(&|r| r.milliwatts),
                        cpu_percent: each(&|r| r.cpu_percent),
                        wakeups_per_sec: each(&|r| r.wakeups_per_sec),
                    }
                })
                .collect();
            out.push(Summary {
                scenario: (*scenario).to_owned(),
                browser: browser.clone(),
                runs: of.len(),
                milliwatts: spread(&|r| r.milliwatts),
                cpu_percent: spread(&|r| r.cpu_percent),
                wakeups_per_sec: spread(&|r| r.wakeups_per_sec),
                idle_wakeups_per_sec: spread(&|r| r.idle_wakeups_per_sec),
                roles,
                front: of.iter().map(|r| r.front.clone()).collect(),
                fps: of.iter().filter_map(|r| r.fps).collect(),
                visible_pages: of.iter().map(|r| r.visible_pages).collect(),
            });
        }
    }
    out
}

/// The table: for each scenario, each browser's total with its range, its roles,
/// and how it compares with the first browser.
pub(crate) fn table(summaries: &[Summary]) -> String {
    let mut out = String::new();
    let mut scenario = "";
    let mut first: Option<&Summary> = None;
    for s in summaries {
        if s.scenario != scenario {
            scenario = &s.scenario;
            first = Some(s);
            let _ = writeln!(out, "\n{}", s.scenario);
            let _ = writeln!(
                out,
                "  {:<14}{:>5}{:>9}{:>17}{:>8}{:>8}{:>11}{:>8}",
                "browser", "runs", "mW", "range", "J/min", "CPU %", "wakeups/s", "idle/s"
            );
        }
        let _ = writeln!(
            out,
            "  {:<14}{:>5}{:>9.1}{:>17}{:>8.2}{:>8.2}{:>11.1}{:>8.1}",
            s.browser,
            s.runs,
            s.milliwatts.median,
            format!("{:.1} to {:.1}", s.milliwatts.min, s.milliwatts.max),
            s.milliwatts.median * 0.06,
            s.cpu_percent.median,
            s.wakeups_per_sec.median,
            s.idle_wakeups_per_sec.median,
        );
        for role in &s.roles {
            let _ = writeln!(
                out,
                "    {:<12}{:>14.1}{:>17}{:>16.2}{:>11.1}",
                role.role.label(),
                role.milliwatts.median,
                format!("{:.1} to {:.1}", role.milliwatts.min, role.milliwatts.max),
                role.cpu_percent.median,
                role.wakeups_per_sec.median,
            );
        }
        if let Some(base) = first.filter(|b| b.browser != s.browser) {
            let _ = writeln!(out, "    {}", compare(s, base));
        }
        let shown: Vec<&str> = s
            .front
            .iter()
            .map(|f| f.as_deref().unwrap_or("?"))
            .collect();
        let visible: Vec<String> = s.visible_pages.iter().map(usize::to_string).collect();
        let _ = write!(
            out,
            "    front page {}, pages visible {}",
            shown.join(", "),
            visible.join(", ")
        );
        if !s.fps.is_empty() {
            let fps: Vec<String> = s.fps.iter().map(u32::to_string).collect();
            let _ = write!(out, ", scrolled at {} fps", fps.join(", "));
        }
        let _ = writeln!(out);
    }
    out
}

/// `s` next to `base`: the ratio of medians, and whether the ranges overlap.
fn compare(s: &Summary, base: &Summary) -> String {
    let ratio = if base.milliwatts.median > 0.0 {
        s.milliwatts.median / base.milliwatts.median
    } else {
        f64::NAN
    };
    let apart = if s.milliwatts.min > base.milliwatts.max {
        format!("every run above every {} run", base.browser)
    } else if s.milliwatts.max < base.milliwatts.min {
        format!("every run below every {} run", base.browser)
    } else {
        "ranges overlap".to_owned()
    };
    format!("{ratio:.2}x {}'s energy, {apart}", base.browser)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_energy::RoleRate;

    fn run(browser: &str, mw: f64) -> RunResult {
        let rate = Rate {
            milliwatts: mw,
            cpu_percent: mw / 100.0,
            wakeups_per_sec: mw,
            idle_wakeups_per_sec: 1.0,
            billed_milliwatts: 0.0,
        };
        RunResult {
            browser: browser.into(),
            scenario: "idle".into(),
            run: 1,
            secs: 60.0,
            total: rate,
            roles: vec![RoleRate {
                role: Role::Browser,
                count: 1,
                rate,
            }],
            top: Vec::new(),
            front: Some("visible".into()),
            front_states: Vec::new(),
            visible_pages: 1,
            fps: None,
            hosts: Vec::new(),
        }
    }

    #[test]
    fn spreads_take_the_median_and_the_ends() {
        let s = Spread::of(&[3.0, 1.0, 2.0, 10.0]);
        assert!((s.median - 2.5).abs() < 1e-9);
        assert!((s.min - 1.0).abs() < 1e-9 && (s.max - 10.0).abs() < 1e-9);
        assert_eq!(Spread::of(&[]), Spread::default());
    }

    #[test]
    fn the_table_compares_each_browser_with_the_first() {
        let runs = [
            run("tandem", 100.0),
            run("tandem", 120.0),
            run("chrome", 300.0),
        ];
        let browsers = ["tandem".to_owned(), "chrome".to_owned()];
        let summaries = summarize(&["idle", "video"], &browsers, &runs);
        assert_eq!(summaries.len(), 2);
        assert!((summaries[0].milliwatts.median - 110.0).abs() < 1e-9);
        let text = table(&summaries);
        assert!(
            text.contains("2.73x tandem's energy, every run above every tandem run"),
            "{text}"
        );
        assert!(text.contains("front page visible, visible, pages visible 1, 1"));
    }
}
