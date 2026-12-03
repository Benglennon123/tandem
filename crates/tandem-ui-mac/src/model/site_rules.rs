//! Site rules on the agents page: the human's rules for agents, grouped by site,
//! and the form that adds or edits one. Plain data, so it is tested here. See
//! ADR 0051.

use tandem_core::{RuleAuthor, SiteRule};

/// The page's heading, and the row in the agents page's list that shows it.
pub const TITLE: &str = "Site rules";
/// The quiet line under the heading.
pub const ABOUT: &str = "What agents should and shouldn't do on each site.";
/// The button that adds the rule in the form.
pub const ADD: &str = "Add rule";
/// The button that saves an edited rule.
pub const SAVE: &str = "Save";
/// The button that leaves editing.
pub const CANCEL: &str = "Cancel";
/// The button on a rule that loads it into the form.
pub const EDIT: &str = "Edit";
/// The button on a rule that removes it.
pub const REMOVE: &str = "Remove";
/// Placeholder in the site field.
pub const SITE_PLACEHOLDER: &str = "bank.example";
/// Placeholder in the rule field.
pub const RULE_PLACEHOLDER: &str = "Never submit forms on this site";
/// The line under the form.
pub const HINT: &str = "Use *.bank.example to include subdomains. Rules guide agents. \
     The usual approval prompts still apply.";
/// Shown when there are no rules.
pub const EMPTY: &str = "No rules yet. Add one above, or ask an agent to remember one for a site.";

/// What the form is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Form {
    /// Adding a new rule.
    #[default]
    Adding,
    /// Editing the rule with this ID.
    Editing(i64),
}

impl Form {
    /// The form's main button.
    #[must_use]
    pub fn button(self) -> &'static str {
        match self {
            Self::Adding => ADD,
            Self::Editing(_) => SAVE,
        }
    }

    /// True when Cancel shows.
    #[must_use]
    pub fn can_cancel(self) -> bool {
        matches!(self, Self::Editing(_))
    }
}

/// One rule as a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleRow {
    /// The rule's ID, for Edit and Remove.
    pub id: i64,
    /// The rule.
    pub text: String,
    /// Who added it and when, such as `Added by claude on Dec 2, 2026`.
    pub meta: String,
    /// An agent added it, so the line is agent activity.
    pub by_agent: bool,
}

/// The rules of one site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteGroup {
    /// The site, such as `bank.example` or `*.bank.example`.
    pub site: String,
    /// Its rules, oldest first.
    pub rules: Vec<RuleRow>,
}

/// Rules grouped by site. A site sits beside its wildcard, the bare host first.
#[must_use]
pub fn groups(rules: &[SiteRule]) -> Vec<SiteGroup> {
    let mut sorted: Vec<&SiteRule> = rules.iter().collect();
    sorted.sort_by(|a, b| {
        sort_key(&a.site)
            .cmp(&sort_key(&b.site))
            .then(a.id.cmp(&b.id))
    });
    let mut out: Vec<SiteGroup> = Vec::new();
    for rule in sorted {
        let row = RuleRow {
            id: rule.id,
            text: rule.text.clone(),
            meta: meta(rule),
            by_agent: matches!(rule.added_by, RuleAuthor::Agent(_)),
        };
        match out.last_mut() {
            Some(group) if group.site == rule.site => group.rules.push(row),
            _ => out.push(SiteGroup {
                site: rule.site.clone(),
                rules: vec![row],
            }),
        }
    }
    out
}

/// Sorts `*.bank.example` right after `bank.example`.
fn sort_key(site: &str) -> (&str, bool) {
    match site.strip_prefix("*.") {
        Some(host) => (host, true),
        None => (site, false),
    }
}

/// Who added a rule and when.
#[must_use]
pub fn meta(rule: &SiteRule) -> String {
    let who = match &rule.added_by {
        RuleAuthor::Human => "you",
        RuleAuthor::Agent(name) => name.as_str(),
    };
    format!("Added by {who} on {}", date(rule.added_at))
}

/// A day such as `Dec 2, 2026`, in UTC, from seconds since the Unix epoch.
#[must_use]
pub fn date(secs: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (year, month, day) = civil(secs.div_euclid(86_400));
    let month = MONTHS
        .get(usize::try_from(month - 1).unwrap_or(0))
        .copied()
        .unwrap_or("Jan");
    format!("{month} {day}, {year}")
}

/// Year, month and day of `days` since 1970-01-01, by Howard Hinnant's method.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// What went wrong with the form, said to the human.
#[must_use]
pub fn problem(error: &tandem_site_rules::SiteRulesError) -> String {
    use tandem_site_rules::SiteRulesError as E;
    match error {
        E::BadSite(_) => "Use a site such as bank.example, or *.bank.example.".to_owned(),
        E::Empty => "Write the rule first.".to_owned(),
        E::TooLong { max } => format!("Keep the rule to {max} characters or fewer."),
        E::Full { site, max } => format!("{site} already has {max} rules. Remove one first."),
        E::NotFound(_) => "That rule is gone. It may have been removed.".to_owned(),
        E::Sqlite(_) | E::Io(_) => "Couldn't save the rule. Try again.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: i64, site: &str, text: &str, by: RuleAuthor) -> SiteRule {
        SiteRule {
            id,
            site: site.into(),
            text: text.into(),
            added_by: by,
            added_at: 1_796_169_600, // 2026-12-02
        }
    }

    #[test]
    fn rules_group_by_site_with_wildcards_beside_their_host() {
        let rules = [
            rule(3, "*.bank.example", "Read only", RuleAuthor::Human),
            rule(
                1,
                "shop.example",
                "Never buy",
                RuleAuthor::Agent("claude".into()),
            ),
            rule(2, "bank.example", "Never pay", RuleAuthor::Human),
            rule(4, "bank.example", "Ask first", RuleAuthor::Human),
        ];
        let groups = groups(&rules);
        let sites: Vec<_> = groups.iter().map(|g| g.site.as_str()).collect();
        assert_eq!(sites, ["bank.example", "*.bank.example", "shop.example"]);
        let bank: Vec<_> = groups[0].rules.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(bank, ["Never pay", "Ask first"]);
        assert!(groups[2].rules[0].by_agent);
        assert_eq!(groups[2].rules[0].meta, "Added by claude on Dec 2, 2026");
        assert_eq!(groups[0].rules[0].meta, "Added by you on Dec 2, 2026");
    }

    #[test]
    fn dates_read_as_days() {
        assert_eq!(date(0), "Jan 1, 1970");
        assert_eq!(date(951_782_400), "Feb 29, 2000");
        assert_eq!(date(1_796_169_600 + 86_399), "Dec 2, 2026");
    }

    #[test]
    fn the_form_says_what_it_does() {
        assert_eq!(Form::Adding.button(), "Add rule");
        assert!(!Form::Adding.can_cancel());
        assert_eq!(Form::Editing(4).button(), "Save");
        assert!(Form::Editing(4).can_cancel());
    }

    #[test]
    fn problems_read_plainly() {
        use tandem_site_rules::SiteRulesError as E;
        assert_eq!(
            problem(&E::BadSite("*.com".into())),
            "Use a site such as bank.example, or *.bank.example."
        );
        assert_eq!(
            problem(&E::TooLong { max: 200 }),
            "Keep the rule to 200 characters or fewer."
        );
        assert!(!problem(&E::Empty).contains("rule needs"));
    }
}
