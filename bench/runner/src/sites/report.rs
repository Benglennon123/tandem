//! A run's results: every visit judged, blocking on and off compared, written as JSON
//! and as a short summary a human reads.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::diff::{self, Difference};
use super::list::Site;
use super::logscan;
use super::observe::{Mode, Observation, Origin};
use super::runs;
use super::verdict::{self, Assessment, Verdict};

/// One visit and its verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    /// What the browser saw.
    pub observation: Observation,
    /// The verdict.
    pub assessment: Assessment,
    /// Each run's verdict, in run order, when the site ran more than once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<Verdict>,
    /// The other runs' visits, kept so a saved run can be judged again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Observation>,
}

impl Visit {
    /// Whether its runs disagreed.
    pub fn flaky(&self) -> bool {
        self.runs.iter().any(|v| Some(v) != self.runs.first())
    }
}

/// One site's visits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteResult {
    /// The site, as listed when the run was judged.
    pub site: Site,
    /// One visit per browser that ran.
    pub visits: Vec<Visit>,
    /// Blocking on against off, when both ran.
    #[serde(default)]
    pub blocking: Option<Difference>,
}

impl SiteResult {
    /// The visit in `mode`, if that browser ran.
    pub fn visit(&self, mode: Mode) -> Option<&Visit> {
        self.visits.iter().find(|v| v.observation.mode == mode)
    }
}

/// A whole run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Results {
    /// When it ran, as the runner names its files.
    pub when: String,
    /// The user agent each browser sent.
    #[serde(default)]
    pub user_agents: Vec<(Mode, String)>,
    /// Every site.
    pub sites: Vec<SiteResult>,
}

/// Judges `observations` of `sites` and compares blocking on with off.
pub fn assemble(when: &str, sites: &[Site], observations: Vec<Observation>) -> Results {
    let mut user_agents: Vec<(Mode, String)> = Vec::new();
    for obs in &observations {
        if let Some(p) = obs.probe.as_ref().filter(|p| !p.ua.is_empty())
            && !user_agents.iter().any(|(m, _)| *m == obs.mode)
        {
            user_agents.push((obs.mode, p.ua.clone()));
        }
    }
    user_agents.sort();
    let sites = sites
        .iter()
        .filter_map(|site| {
            let visits: Vec<Visit> = [Mode::On, Mode::Off, Mode::Chrome]
                .into_iter()
                .filter_map(|mode| {
                    let runs = observations
                        .iter()
                        .filter(|o| o.site == site.name && o.mode == mode)
                        .map(|o| {
                            let observation = resort(o.clone());
                            Visit {
                                assessment: verdict::assess(site, &observation),
                                observation,
                                runs: Vec::new(),
                                others: Vec::new(),
                            }
                        })
                        .collect();
                    runs::combine(runs)
                })
                .collect();
            if visits.is_empty() {
                return None;
            }
            let mut result = SiteResult {
                site: site.clone(),
                visits,
                blocking: None,
            };
            if let (Some(on), Some(off)) = (result.visit(Mode::On), result.visit(Mode::Off)) {
                result.blocking = Some(diff::compare(
                    (&on.observation, &on.assessment),
                    (&off.observation, &off.assessment),
                ));
            }
            Some(result)
        })
        .collect();
    Results {
        when: when.to_owned(),
        user_agents,
        sites,
    }
}

/// Sorts a tandem visit's console errors again, so a run judged again with `--from`
/// follows the current rules. Chrome's are all the site's.
fn resort(mut obs: Observation) -> Observation {
    if obs.mode != Mode::Chrome {
        for c in &mut obs.console {
            c.origin = logscan::origin(&c.source, &c.text, &obs.blocked);
        }
    }
    obs
}

/// Every observation in `results`, to judge again with a newer site list.
pub fn observations(results: Results) -> Vec<Observation> {
    results
        .sites
        .into_iter()
        .flat_map(|s| {
            s.visits
                .into_iter()
                .flat_map(|v| std::iter::once(v.observation).chain(v.others))
        })
        .collect()
}

fn counts(results: &Results, mode: Mode) -> Option<String> {
    let verdicts: Vec<Verdict> = results
        .sites
        .iter()
        .filter_map(|s| s.visit(mode))
        .map(|v| v.assessment.verdict)
        .collect();
    if verdicts.is_empty() {
        return None;
    }
    let n = |v| verdicts.iter().filter(|x| **x == v).count();
    Some(format!(
        "{}: {} work, {} degraded, {} broken.",
        mode.label(),
        n(Verdict::Works),
        n(Verdict::Degraded),
        n(Verdict::Broken)
    ))
}

/// What Chrome made of a site tandem had trouble with.
fn in_chrome(site: &SiteResult, verdict: Verdict) -> String {
    let Some(chrome) = site.visit(Mode::Chrome) else {
        return String::new();
    };
    let on = site.visit(Mode::On).map(|v| &v.assessment.reasons);
    let a = &chrome.assessment;
    match a.verdict {
        Verdict::Works => " Works in Chrome.".to_owned(),
        _ if Some(&a.reasons) == on => " The same in Chrome, so it is the site's.".to_owned(),
        c => format!(
            " In Chrome: {}{}, {}.",
            c.label(),
            if c < verdict { ", better" } else { "" },
            a.reasons.first().map_or("", String::as_str)
        ),
    }
}

/// The sites tandem, as it ships, did worse on than Chrome: the list to work from.
/// Empty when Chrome did not run.
fn worse_than_chrome(results: &Results) -> String {
    let rows: Vec<(&SiteResult, &Visit, &Visit)> = results
        .sites
        .iter()
        .filter_map(|s| Some((s, s.visit(Mode::On)?, s.visit(Mode::Chrome)?)))
        .filter(|(_, t, c)| t.assessment.verdict > c.assessment.verdict)
        .collect();
    if !results
        .sites
        .iter()
        .any(|s| s.visit(Mode::Chrome).is_some())
    {
        return String::new();
    }
    let mut out = String::from("## Worse than Chrome\n\n");
    if rows.is_empty() {
        out.push_str("tandem did as well as Chrome on every site.\n\n");
        return out;
    }
    for (s, t, c) in rows {
        let flaky = if t.flaky() { " Flaky." } else { "" };
        let _ = writeln!(
            out,
            "- **{}**: {} in tandem, {} in Chrome. {}.{flaky}",
            s.site.name,
            t.assessment.verdict.label(),
            c.assessment.verdict.label(),
            t.assessment.reasons.join("; ")
        );
    }
    out.push('\n');
    out
}

/// The summary a human reads.
pub fn markdown(results: &Results) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Site compatibility, {}\n", results.when);
    let off = results.sites.iter().any(|s| s.visit(Mode::Off).is_some());
    let _ = writeln!(
        out,
        "{} sites, logged out. tandem runs with blocking on as it ships{}.\n",
        results.sites.len(),
        if off { ", then off" } else { "" }
    );
    let most = runs::most(results);
    if most > 1 {
        let _ = writeln!(
            out,
            "Each site ran {most} times in each browser. A site's verdict is what most runs \
             got. A site whose runs disagreed is marked flaky.\n"
        );
    }
    for mode in [Mode::On, Mode::Off, Mode::Chrome] {
        if let Some(line) = counts(results, mode) {
            let _ = writeln!(out, "- {line}");
        }
    }
    out.push('\n');

    out.push_str(&worse_than_chrome(results));

    for (verdict, heading) in [(Verdict::Broken, "Broken"), (Verdict::Degraded, "Degraded")] {
        let rows: Vec<&SiteResult> = results
            .sites
            .iter()
            .filter(|s| {
                s.visit(Mode::On)
                    .is_some_and(|v| v.assessment.verdict == verdict && !v.assessment.known)
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        let _ = writeln!(out, "## {heading}\n");
        for s in rows {
            let Some(v) = s.visit(Mode::On) else { continue };
            let flaky = if v.flaky() {
                format!(" Flaky: {}.", runs::list(v))
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "- **{}** ({}): {}.{}{flaky}",
                s.site.name,
                s.site.kind,
                v.assessment.reasons.join("; "),
                in_chrome(s, verdict)
            );
        }
        out.push('\n');
    }

    let known: Vec<&SiteResult> = results
        .sites
        .iter()
        .filter(|s| s.visit(Mode::On).is_some_and(|v| v.assessment.known))
        .collect();
    if !known.is_empty() {
        let _ = writeln!(out, "## Known limits\n");
        for s in known {
            let Some(v) = s.visit(Mode::On) else { continue };
            let _ = writeln!(
                out,
                "- **{}** ({}): {}. Known: {}",
                s.site.name,
                v.assessment.verdict.label(),
                v.assessment.reasons.join("; "),
                s.site.known.as_deref().unwrap_or_default()
            );
        }
        out.push('\n');
    }

    out.push_str(&runs::flaky_section(results));

    let suspects: Vec<&SiteResult> = results
        .sites
        .iter()
        .filter(|s| s.blocking.as_ref().is_some_and(|d| d.suspect))
        .collect();
    if results.sites.iter().any(|s| s.blocking.is_some()) {
        let _ = writeln!(out, "## Blocking on against off\n");
        if suspects.is_empty() {
            let _ = writeln!(
                out,
                "No site lost content, media or forms with blocking on.\n"
            );
        }
        for s in suspects {
            let Some(d) = &s.blocking else { continue };
            let _ = writeln!(
                out,
                "- **{}**, likely false positive: {}.",
                s.site.name,
                d.findings.join("; ")
            );
        }
        out.push('\n');
    }

    let modes: Vec<Mode> = [Mode::On, Mode::Off, Mode::Chrome]
        .into_iter()
        .filter(|m| results.sites.iter().any(|s| s.visit(*m).is_some()))
        .collect();
    let _ = writeln!(out, "## Every site\n");
    let mut head = "| Site | Kind |".to_owned();
    let mut rule = "|---|---|".to_owned();
    for m in &modes {
        let _ = write!(head, " {} |", m.label());
        rule.push_str("---|");
    }
    head.push_str(" Blocked | Console errors | Load ms |");
    rule.push_str("---:|---:|---:|");
    let _ = writeln!(out, "{head}\n{rule}");
    for s in &results.sites {
        let _ = write!(out, "| {} | {} |", s.site.name, s.site.kind);
        for m in &modes {
            let cell = s.visit(*m).map_or("-", |v| v.assessment.verdict.label());
            let flaky = if s.visit(*m).is_some_and(Visit::flaky) {
                ", flaky"
            } else {
                ""
            };
            let _ = write!(out, " {cell}{flaky} |");
        }
        let on = s.visit(Mode::On).map(|v| &v.observation);
        let _ = writeln!(
            out,
            " {} | {} | {} |",
            on.map_or(0, |o| o.blocked.len()),
            on.map_or(0, |o| o.console_from(Origin::Site)),
            on.map_or(0, |o| o.load_ms)
        );
    }
    let refused = results
        .sites
        .iter()
        .filter(|s| {
            s.visit(Mode::On)
                .is_some_and(|v| v.observation.console_from(Origin::Refused) > 0)
        })
        .count();
    if refused > 0 {
        let _ = writeln!(
            out,
            "\nOn {refused} sites a sandboxed frame refused tandem's media watcher and logged \
             \"Blocked script execution\". Harmless, and not counted above."
        );
    }
    for (mode, ua) in &results.user_agents {
        let _ = write!(out, "\n{} sent `{ua}`.", mode.label());
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::verdict::tests::{seen, site};

    fn obs(mode: Mode, visible: [bool; 2]) -> Observation {
        let mut o = seen(visible);
        o.mode = mode;
        o
    }

    #[test]
    fn a_run_assembles_and_summarises() {
        let sites = vec![site(None)];
        let results = assemble(
            "2026-12-04",
            &sites,
            vec![
                obs(Mode::Off, [true, true]),
                obs(Mode::On, [true, false]),
                obs(Mode::Chrome, [true, true]),
            ],
        );
        let s = &results.sites[0];
        assert_eq!(s.visits.len(), 3);
        assert_eq!(s.visits[0].observation.mode, Mode::On);
        assert!(s.blocking.as_ref().unwrap().suspect);
        let md = markdown(&results);
        assert!(
            md.contains("- tandem: 0 work, 1 degraded, 0 broken."),
            "{md}"
        );
        assert!(
            md.contains("- **news** (news): missing: h1. Works in Chrome."),
            "{md}"
        );
        assert!(md.contains("- **news**, likely false positive"), "{md}");
        assert!(
            md.contains("| news | news | degraded | works | works | 0 | 0 | 0 |"),
            "{md}"
        );
    }

    #[test]
    fn results_round_trip_and_judge_again() {
        let sites = vec![site(None)];
        let results = assemble("t", &sites, vec![obs(Mode::On, [true, true])]);
        let text = serde_json::to_string(&results).unwrap();
        let back: Results = serde_json::from_str(&text).unwrap();
        assert_eq!(back, results);
        let again = assemble("t", &sites, observations(back));
        assert_eq!(again, results);
        assert!(markdown(&again).contains("Every site"));
        assert!(!markdown(&again).contains("Blocking on against off"));
    }

    #[test]
    fn a_problem_chrome_shares_is_the_sites() {
        let sites = vec![site(None)];
        let results = assemble(
            "t",
            &sites,
            vec![
                obs(Mode::On, [false, false]),
                obs(Mode::Chrome, [false, false]),
            ],
        );
        let md = markdown(&results);
        assert!(md.contains("The same in Chrome, so it is the site's."));
        assert!(
            md.contains("tandem did as well as Chrome on every site."),
            "{md}"
        );
    }

    #[test]
    fn sites_worse_than_in_chrome_come_first() {
        let sites = vec![site(None)];
        let results = assemble(
            "t",
            &sites,
            vec![
                obs(Mode::On, [true, false]),
                obs(Mode::Chrome, [true, true]),
            ],
        );
        let md = markdown(&results);
        assert!(
            md.contains("- **news**: degraded in tandem, works in Chrome. missing: h1."),
            "{md}"
        );
    }
}
