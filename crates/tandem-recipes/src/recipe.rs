//! The recipe format: one versioned JSON file per recipe.

use serde::{Deserialize, Serialize};

use crate::locate::Locator;

/// The file format's version.
pub const VERSION: u32 = 1;

/// One input a recipe takes. Its value comes with each run and is never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Param {
    /// The name the script reads, as `params.<name>`.
    pub name: String,
    /// What to pass, for the human and the agent.
    #[serde(default)]
    pub description: String,
}

/// A target the proving run found, and how it looked then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// What the script asked `locate` for, with the proving run's inputs.
    pub locator: Locator,
    /// The node it matched, as one outline line.
    pub seen: String,
}

/// What the human approved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    /// [`Recipe::fingerprint`] when they approved it.
    pub fingerprint: String,
    /// When, in seconds since the Unix epoch.
    pub at: u64,
}

/// How runs went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    /// Runs started.
    pub runs: u32,
    /// Runs that finished without stopping.
    pub passed: u32,
    /// Why the last run stopped, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_stop: Option<String>,
}

/// A code mode script that worked, kept for one site with named inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    /// The format's version, [`VERSION`].
    pub version: u32,
    /// A short slug, unique on its site.
    pub name: String,
    /// The origin it runs on.
    pub site: String,
    /// One line on what it does.
    pub description: String,
    /// The path the proving run started on.
    #[serde(default)]
    pub starts_at: String,
    /// The inputs it takes.
    #[serde(default)]
    pub params: Vec<Param>,
    /// The script: the body of an async function that reads `params` and `tab`.
    pub code: String,
    /// What the proving run found, in order.
    #[serde(default)]
    pub targets: Vec<Target>,
    /// When it was saved, in seconds since the Unix epoch.
    #[serde(default)]
    pub saved_at: u64,
    /// The human's approval, if given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<Approval>,
    /// How runs went.
    #[serde(default)]
    pub stats: Stats,
}

impl Recipe {
    /// A fingerprint of what the human approves: the site, the script and the inputs.
    /// FNV-1a, so it catches changes, not attackers.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let params: Vec<(&str, &str)> = self
            .params
            .iter()
            .map(|p| (p.name.as_str(), p.description.as_str()))
            .collect();
        let canonical = serde_json::json!([self.site, self.code, params]).to_string();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in canonical.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{hash:016x}")
    }

    /// Whether the human approved this recipe as it is now.
    #[must_use]
    pub fn is_approved(&self) -> bool {
        self.approved
            .as_ref()
            .is_some_and(|a| a.fingerprint == self.fingerprint())
    }

    /// Marks it approved as it is now.
    pub fn approve(&mut self, at: u64) {
        self.approved = Some(Approval {
            fingerprint: self.fingerprint(),
            at,
        });
    }

    /// The inputs `given` is missing, and the ones it has that the recipe does not take.
    #[must_use]
    pub fn check_params(&self, given: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
        let mut problems: Vec<String> = self
            .params
            .iter()
            .filter(|p| !given.contains_key(&p.name))
            .map(|p| format!("missing `{}`: {}", p.name, p.description))
            .collect();
        problems.extend(
            given
                .keys()
                .filter(|k| !self.params.iter().any(|p| &p.name == *k))
                .map(|k| format!("`{k}` is not an input of this recipe")),
        );
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Recipe {
        Recipe {
            version: VERSION,
            name: "ship-orders".to_owned(),
            site: "http://127.0.0.1:8740".to_owned(),
            description: "Mark a customer's pending orders shipped".to_owned(),
            starts_at: "/r/abc/chore/orders/page-1.html".to_owned(),
            params: vec![Param {
                name: "customer".to_owned(),
                description: "Their full name".to_owned(),
            }],
            code: "return params.customer;".to_owned(),
            targets: Vec::new(),
            saved_at: 1,
            approved: None,
            stats: Stats::default(),
        }
    }

    #[test]
    fn a_change_after_approval_needs_approval_again() {
        let mut recipe = sample();
        assert!(!recipe.is_approved());
        recipe.approve(5);
        assert!(recipe.is_approved());
        recipe.stats.runs = 3;
        assert!(recipe.is_approved(), "stats are not part of it");
        recipe.code.push_str(" // more");
        assert!(!recipe.is_approved());
    }

    #[test]
    fn params_must_match_the_inputs() {
        let recipe = sample();
        let ok = json!({ "customer": "Hana Kim" });
        assert!(recipe.check_params(ok.as_object().unwrap()).is_empty());
        let bad = json!({ "who": "Hana Kim" });
        let problems = recipe.check_params(bad.as_object().unwrap());
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].starts_with("missing `customer`"));
    }

    #[test]
    fn files_round_trip() {
        let mut recipe = sample();
        recipe.approve(9);
        let text = serde_json::to_string(&recipe).unwrap();
        let back: Recipe = serde_json::from_str(&text).unwrap();
        assert_eq!(back, recipe);
        assert!(back.is_approved());
    }
}
