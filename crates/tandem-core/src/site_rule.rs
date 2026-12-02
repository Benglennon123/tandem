//! Site rules: one line of plain text the human keeps for a site, which every agent
//! working there is told. Guidance, not enforcement. See ADR 0050.

use serde::{Deserialize, Serialize};

/// The longest a rule may be, in characters.
pub const MAX_RULE_CHARS: usize = 200;

/// The most rules one site may hold.
pub const MAX_RULES_PER_SITE: usize = 20;

/// Who added a rule.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "name")]
pub enum RuleAuthor {
    /// The human, in Settings.
    Human,
    /// An agent, by display name, through `addSiteRule`.
    Agent(String),
}

/// One rule for a site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteRule {
    /// The rule's row ID, stable for its life.
    pub id: i64,
    /// The site pattern: a host such as `bank.example`, or `*.bank.example` for it
    /// and every subdomain.
    pub site: String,
    /// The rule, one line.
    pub text: String,
    /// Who added it.
    pub added_by: RuleAuthor,
    /// When it was added, in seconds since the Unix epoch.
    pub added_at: i64,
}

/// What an agent is told about a site's rules, such as
/// `rules for bank.example. Follow them:\n- Never submit forms`. A rule an agent
/// added says so, so later agents can tell it from the human's. `None` when there
/// are none.
#[must_use]
pub fn brief(host: &str, rules: &[SiteRule]) -> Option<String> {
    if rules.is_empty() {
        return None;
    }
    let mut out = format!("rules for {host}. Follow them:");
    for rule in rules {
        out.push_str("\n- ");
        out.push_str(&rule.text);
        if let RuleAuthor::Agent(name) = &rule.added_by {
            out.push_str(" (added by ");
            out.push_str(name);
            out.push(')');
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(text: &str) -> SiteRule {
        SiteRule {
            id: 1,
            site: "bank.example".into(),
            text: text.into(),
            added_by: RuleAuthor::Human,
            added_at: 0,
        }
    }

    #[test]
    fn a_brief_lists_each_rule_and_marks_an_agents() {
        assert_eq!(brief("bank.example", &[]), None);
        let mut agents = rule("Export is in the menu");
        agents.added_by = RuleAuthor::Agent("claude".into());
        assert_eq!(
            brief("bank.example", &[rule("Never submit forms"), agents]).as_deref(),
            Some(
                "rules for bank.example. Follow them:\n- Never submit forms\n- Export is in the menu (added by claude)"
            )
        );
    }

    #[test]
    fn authors_read_plainly_as_json() {
        let json = serde_json::to_value(RuleAuthor::Agent("claude".into())).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "agent", "name": "claude" })
        );
        let json = serde_json::to_value(RuleAuthor::Human).unwrap();
        assert_eq!(json, serde_json::json!({ "kind": "human" }));
    }
}
