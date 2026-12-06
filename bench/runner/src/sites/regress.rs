//! Regression mode: a run against a kept baseline, reporting only what changed.
//!
//! The baseline is judged again with the current site list and rules, so a change to a
//! rule never reads as a change in a site. A site counts as changed in a browser when
//! its verdict moved. A change the site's own runs also disagreed on is marked flaky.

use std::fmt::Write as _;

use super::observe::Mode;
use super::report::{Results, Visit};
use super::verdict::Verdict;

/// One site whose verdict moved in one browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The site.
    pub site: String,
    /// The browser.
    pub mode: Mode,
    /// The verdict in the baseline.
    pub before: Verdict,
    /// The verdict now.
    pub after: Verdict,
    /// Why, now. Empty when it works now.
    pub reasons: Vec<String>,
    /// Whether the site's runs, now or then, disagreed.
    pub flaky: bool,
}

/// Every site whose verdict moved, in the browsers both runs had.
pub fn compare(before: &Results, now: &Results) -> Vec<Change> {
    let mut changes = Vec::new();
    for site in &now.sites {
        let Some(old) = before.sites.iter().find(|s| s.site.name == site.site.name) else {
            continue;
        };
        for visit in &site.visits {
            let mode = visit.observation.mode;
            let Some(was) = old.visit(mode) else { continue };
            let (b, a) = (was.assessment.verdict, visit.assessment.verdict);
            if a == b {
                continue;
            }
            changes.push(Change {
                site: site.site.name.clone(),
                mode,
                before: b,
                after: a,
                reasons: visit.assessment.reasons.clone(),
                flaky: visit.flaky() || was.flaky() || seen_in(visit, b),
            });
        }
    }
    changes
}

/// Whether any of `visit`'s runs got `verdict`.
fn seen_in(visit: &Visit, verdict: Verdict) -> bool {
    visit.runs.contains(&verdict)
}

/// The changes, for a human. Worse first.
pub fn markdown(before: &Results, now: &Results) -> String {
    let changes = compare(before, now);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# Site compatibility, {} against {}\n",
        now.when, before.when
    );
    let compared = now
        .sites
        .iter()
        .filter(|s| before.sites.iter().any(|b| b.site.name == s.site.name))
        .count();
    if changes.is_empty() {
        let _ = writeln!(
            out,
            "Nothing changed on the {compared} sites both runs visited."
        );
        return out;
    }
    let _ = writeln!(
        out,
        "{} changes on the {compared} sites both runs visited.\n",
        changes.len()
    );
    for (title, worse) in [("Worse", true), ("Better", false)] {
        let rows: Vec<&Change> = changes
            .iter()
            .filter(|c| (c.after > c.before) == worse)
            .collect();
        if rows.is_empty() {
            continue;
        }
        let _ = writeln!(out, "## {title}\n");
        for c in rows {
            let why = if c.reasons.is_empty() {
                String::new()
            } else {
                format!(": {}", c.reasons.join("; "))
            };
            let _ = writeln!(
                out,
                "- **{}**, {}: {} to {}{why}.{}",
                c.site,
                c.mode.label(),
                c.before.label(),
                c.after.label(),
                if c.flaky { " Flaky." } else { "" }
            );
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::observe::Observation;
    use crate::sites::report::assemble;
    use crate::sites::verdict::tests::{seen, site};

    fn obs(mode: Mode, run: u32, visible: [bool; 2]) -> Observation {
        let mut o = seen(visible);
        o.mode = mode;
        o.run = run;
        o
    }

    #[test]
    fn only_moved_verdicts_are_reported() {
        let sites = vec![site(None)];
        let before = assemble(
            "a",
            &sites,
            vec![
                obs(Mode::On, 0, [true, true]),
                obs(Mode::Chrome, 0, [true, true]),
            ],
        );
        let same = assemble(
            "b",
            &sites,
            vec![
                obs(Mode::On, 0, [true, true]),
                obs(Mode::Chrome, 0, [true, true]),
            ],
        );
        assert!(compare(&before, &same).is_empty());
        assert!(markdown(&before, &same).contains("Nothing changed on the 1 sites"));

        let worse = assemble(
            "c",
            &sites,
            vec![
                obs(Mode::On, 0, [true, false]),
                obs(Mode::Chrome, 0, [true, true]),
            ],
        );
        let changes = compare(&before, &worse);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].mode, Mode::On);
        assert!(!changes[0].flaky);
        let md = markdown(&before, &worse);
        assert!(md.contains("## Worse"), "{md}");
        assert!(
            md.contains("- **news**, tandem: works to degraded: missing: h1."),
            "{md}"
        );
    }

    #[test]
    fn a_change_its_runs_disagreed_on_is_flaky() {
        let sites = vec![site(None)];
        let before = assemble("a", &sites, vec![obs(Mode::On, 0, [true, true])]);
        let now = assemble(
            "b",
            &sites,
            vec![
                obs(Mode::On, 0, [true, false]),
                obs(Mode::On, 1, [true, true]),
                obs(Mode::On, 2, [true, false]),
            ],
        );
        let changes = compare(&before, &now);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].flaky);
    }
}
