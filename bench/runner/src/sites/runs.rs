//! Repeat runs. With `--runs N` each browser visits each site N times. A site's verdict
//! is what most runs got, so it works only if more than half its runs work. Runs that
//! disagree mark the site flaky, so one bad visit is told apart from a real break.

use std::fmt::Write as _;

use super::observe::Mode;
use super::report::{Results, SiteResult, Visit};
use super::verdict::Verdict;

/// Which of `verdicts` stands for them all: the first run with the median verdict.
/// With an even count the worse middle one counts, so a tie never reads as working.
pub fn representative(verdicts: &[Verdict]) -> usize {
    let mut sorted = verdicts.to_vec();
    sorted.sort();
    let Some(median) = sorted.get(sorted.len() / 2) else {
        return 0;
    };
    verdicts.iter().position(|v| v == median).unwrap_or(0)
}

/// Builds one visit from every run in one browser, the chosen one first.
pub fn combine(mut runs: Vec<Visit>) -> Option<Visit> {
    runs.sort_by_key(|v| v.observation.run);
    let verdicts: Vec<Verdict> = runs.iter().map(|v| v.assessment.verdict).collect();
    let chosen = representative(&verdicts);
    if chosen >= runs.len() {
        return None;
    }
    let mut visit = runs.remove(chosen);
    if verdicts.len() > 1 {
        visit.runs = verdicts;
        visit.others = runs.into_iter().map(|v| v.observation).collect();
    }
    Some(visit)
}

/// The most runs any visit in `results` had.
pub fn most(results: &Results) -> usize {
    results
        .sites
        .iter()
        .flat_map(|s| &s.visits)
        .map(|v| v.runs.len().max(1))
        .max()
        .unwrap_or(1)
}

/// The verdicts of each run, as "works, broken, works".
pub fn list(visit: &Visit) -> String {
    visit
        .runs
        .iter()
        .map(|v| v.label())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The report's section on flaky sites, empty when none was.
pub fn flaky_section(results: &Results) -> String {
    let rows: Vec<(&SiteResult, Mode, &Visit)> = results
        .sites
        .iter()
        .flat_map(|s| {
            s.visits
                .iter()
                .filter(|v| v.flaky())
                .map(move |v| (s, v.observation.mode, v))
        })
        .collect();
    if rows.is_empty() {
        return String::new();
    }
    let mut out =
        String::from("## Flaky\n\nRuns that disagreed. The verdict is what most of them got.\n\n");
    for (s, mode, v) in rows {
        let _ = writeln!(
            out,
            "- **{}**, {}: {}. Counted {}.",
            s.site.name,
            mode.label(),
            list(v),
            v.assessment.verdict.label()
        );
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::observe::Observation;
    use crate::sites::report::{assemble, markdown, observations};
    use crate::sites::verdict::tests::{seen, site};

    fn run(n: u32, visible: [bool; 2]) -> Observation {
        let mut o = seen(visible);
        o.run = n;
        o
    }

    #[test]
    fn runs_that_disagree_are_flaky_and_kept() {
        let sites = vec![site(None)];
        let all = vec![
            run(0, [true, true]),
            run(1, [false, false]),
            run(2, [true, true]),
        ];
        let results = assemble("t", &sites, all);
        let v = &results.sites[0].visits[0];
        assert_eq!(v.assessment.verdict, W);
        assert_eq!(v.runs, vec![W, B, W]);
        assert!(v.flaky());
        assert_eq!(v.others.len(), 2);
        let md = markdown(&results);
        assert!(md.contains("Each site ran 3 times"), "{md}");
        assert!(
            md.contains("- **news**, tandem: works, broken, works. Counted works."),
            "{md}"
        );
        assert!(md.contains("| news | news | works, flaky |"), "{md}");
        // Judged again from the saved file, every run is still there.
        let again = assemble("t", &sites, observations(results.clone()));
        assert_eq!(again, results);
    }
    use Verdict::{Broken as B, Degraded as D, Works as W};

    #[test]
    fn most_runs_decide() {
        assert_eq!(representative(&[W]), 0);
        assert_eq!(representative(&[W, B, W]), 0);
        assert_eq!(representative(&[B, W, B]), 0);
        assert_eq!(representative(&[W, D, B]), 1);
        // A tie never reads as working.
        assert_eq!(representative(&[W, B]), 1);
        assert_eq!(representative(&[W, W, B, B]), 2);
        assert_eq!(representative(&[]), 0);
    }
}
