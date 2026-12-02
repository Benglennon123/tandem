//! What a code mode run did, as it goes: the names behind its refs, the targets it found,
//! and whether it typed into a secret field. A proving run is recorded. A replay is
//! also held to a recipe's rules before each call.

use std::collections::HashMap;

use serde_json::Value;

use crate::lint::secret_like;
use crate::locate::Locator;
use crate::recipe::Target;
use crate::site;

/// The most targets a recipe keeps.
const MAX_TARGETS: usize = 200;

/// Ops a recipe may not call: they reach the human's tabs, hand control around, or
/// manage site rules or tailors.
const NOT_IN_RECIPES: &[&str] = &[
    "listHumanTabs",
    "takeTab",
    "releaseTab",
    "handBack",
    "addSiteRule",
    "removeSiteRule",
    "previewTailor",
    "proposeTailor",
    "listTailors",
];

/// Page JavaScript, which could leave the site or type a secret without the replay's
/// checks seeing it.
const PAGE_SCRIPT: &str = "evaluate";

/// Ops whose first argument is not a tab.
const NO_TAB: &[&str] = &["openTab", "listTabs", "listHumanTabs", "readDownload"];

/// Which kind of run this is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// A plain `execute`. Recorded, never refused.
    Prove,
    /// A recipe. Held to its site, kept out of secret fields and the human's tabs.
    Replay {
        /// The recipe's site.
        site: String,
        /// What the proving run found, to show beside a miss.
        targets: Vec<Target>,
    },
}

/// What a successful proving run leaves for `save_recipe`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proven {
    /// The script.
    pub code: String,
    /// The names of the inputs it was given. Never their values.
    pub params: Vec<String>,
    /// The site of the tab it worked in, if known.
    pub site: Option<String>,
    /// The path that tab started on.
    pub starts_at: Option<String>,
    /// The targets it found with `locate`.
    pub targets: Vec<Target>,
    /// The name of a secret field it typed into, if any.
    pub typed_secret: Option<String>,
    /// It ran page JavaScript.
    pub ran_page_script: bool,
}

/// One run's record.
#[derive(Debug)]
pub struct Trace {
    mode: Mode,
    names: HashMap<String, (String, String)>,
    targets: Vec<Target>,
    typed_secret: Option<String>,
    ran_page_script: bool,
    first_tab: Option<Value>,
    first_url: Option<String>,
    calls: usize,
}

impl Trace {
    /// A trace for a run of this kind. `tab` and `url` are the tab it was given and
    /// that tab's page, if any.
    #[must_use]
    pub fn new(mode: Mode, tab: Option<Value>, url: Option<String>) -> Self {
        Self {
            mode,
            names: HashMap::new(),
            targets: Vec::new(),
            typed_secret: None,
            ran_page_script: false,
            first_tab: tab,
            first_url: url,
            calls: 0,
        }
    }

    /// Calls so far.
    #[must_use]
    pub fn calls(&self) -> usize {
        self.calls
    }

    /// Checks a call before it runs.
    ///
    /// # Errors
    /// In a replay, a message when the recipe may not make this call.
    pub fn before(&mut self, op: &str, args: &[Value]) -> Result<(), String> {
        self.calls += 1;
        if self.first_tab.is_none() && !NO_TAB.contains(&op) {
            self.first_tab = args.first().cloned();
        }
        let replay = matches!(self.mode, Mode::Replay { .. });
        if replay && NOT_IN_RECIPES.contains(&op) {
            return Err(format!(
                "{op}: recipes cannot reach the human's tabs or hand control around"
            ));
        }
        if op == PAGE_SCRIPT {
            if replay {
                return Err(format!("{op}: recipes cannot run page JavaScript"));
            }
            self.ran_page_script = true;
        }
        for key in typed_keys(op, args) {
            // A fillForm key is a ref, or the field's label itself.
            let name = self.names.get(&key).map_or(key, |(_, name)| name.clone());
            if secret_like(&name) {
                if replay {
                    return Err(format!(
                        "{op}: recipes never type into \"{name}\". Hand this step to the human with tandem.requestHuman"
                    ));
                }
                self.typed_secret = Some(name.clone());
            }
        }
        if let (Mode::Replay { site, .. }, "navigate") = (&self.mode, op)
            && let Some(Value::String(url)) = args.get(1)
            && !site::is_relative(url)
        {
            let full = if url.contains("://") {
                url.clone()
            } else {
                format!("https://{url}")
            };
            if !site::holds(site, &full) {
                return Err(format!("navigate: this recipe stays on {site}"));
            }
        }
        Ok(())
    }

    /// Records what a call answered.
    pub fn after(&mut self, op: &str, args: &[Value], answer: &Value) {
        if self.first_url.is_none()
            && args.first() == self.first_tab.as_ref()
            && let Some(url) = answer.get("url").and_then(Value::as_str)
        {
            self.first_url = Some(url.to_owned());
        }
        match op {
            "snapshot" => {
                if let Some(nodes) = answer.get("nodes").and_then(Value::as_array) {
                    nodes.iter().for_each(|n| self.remember(n));
                }
            }
            "locate" => {
                self.remember(answer);
                let locator = args
                    .get(1)
                    .and_then(|l| serde_json::from_value::<Locator>(l.clone()).ok());
                let seen = answer.get("line").and_then(Value::as_str);
                if let (Some(locator), Some(seen)) = (locator, seen)
                    && self.targets.len() < MAX_TARGETS
                    && !self.targets.iter().any(|t| t.locator == locator)
                {
                    self.targets.push(Target {
                        locator,
                        seen: seen.to_owned(),
                    });
                }
            }
            _ => {}
        }
    }

    /// The line the proving run matched for a locator like this one: the same role and
    /// name, or failing that the same role and near.
    #[must_use]
    pub fn seen_for(&self, locator: &Locator) -> Option<&str> {
        let Mode::Replay { targets, .. } = &self.mode else {
            return None;
        };
        let same = |t: &&Target, f: fn(&Locator) -> &Option<String>| {
            t.locator.role == locator.role && f(&t.locator) == f(locator)
        };
        targets
            .iter()
            .find(|t| same(t, |l| &l.name))
            .or_else(|| {
                locator
                    .near
                    .as_ref()
                    .and_then(|_| targets.iter().find(|t| same(t, |l| &l.near)))
            })
            .map(|t| t.seen.as_str())
    }

    /// What a successful run leaves to save.
    #[must_use]
    pub fn proven(self, code: String, params: Vec<String>) -> Proven {
        let site = self.first_url.as_deref().and_then(site::of);
        let starts_at = self
            .first_url
            .as_deref()
            .and_then(|u| url::Url::parse(u).ok())
            .map(|u| u.path().to_owned());
        Proven {
            code,
            params,
            site,
            starts_at,
            targets: self.targets,
            typed_secret: self.typed_secret,
            ran_page_script: self.ran_page_script,
        }
    }

    fn remember(&mut self, node: &Value) {
        let text = |k: &str| node.get(k).and_then(Value::as_str);
        if let (Some(r), Some(role)) = (text("ref"), text("role")) {
            let name = text("name").unwrap_or_default();
            self.names
                .insert(r.to_owned(), (role.to_owned(), name.to_owned()));
        }
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            children.iter().for_each(|c| self.remember(c));
        }
    }
}

/// The refs a call types into, or for `fillForm` its keys: refs or labels, sent as
/// `[key, value]` pairs.
fn typed_keys(op: &str, args: &[Value]) -> Vec<String> {
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned);
    match op {
        "typeText" => text(args.get(1)).into_iter().collect(),
        "fillForm" => args
            .get(1)
            .and_then(Value::as_array)
            .map(|fields| fields.iter().filter_map(|f| text(f.get(0))).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SITE: &str = "http://127.0.0.1:8740";

    fn snapshot() -> Value {
        json!({ "nodes": [
            { "ref": "e1", "role": "form", "name": "Sign in", "children": [
                { "ref": "e2", "role": "textbox", "name": "Email" },
                { "ref": "e3", "role": "textbox", "name": "Password" },
            ]},
        ]})
    }

    #[test]
    fn a_proving_run_notes_secret_fields_and_targets() {
        let mut t = Trace::new(Mode::Prove, None, None);
        let tab = json!("t1");
        t.before(
            "navigate",
            &[tab.clone(), json!("http://127.0.0.1:8740/r/x/login")],
        )
        .unwrap();
        t.after(
            "navigate",
            std::slice::from_ref(&tab),
            &json!({ "url": "http://127.0.0.1:8740/r/x/login" }),
        );
        t.after("snapshot", std::slice::from_ref(&tab), &snapshot());
        t.before("typeText", &[tab.clone(), json!("e2"), json!("a@b.c")])
            .unwrap();
        t.before("fillForm", &[tab.clone(), json!([["e3", "x"]])])
            .unwrap();
        let locator = json!({ "role": "button", "name": "Save" });
        let found = json!({ "ref": "e9", "role": "button", "name": "Save", "line": "button \"Save\" [e9]" });
        t.after("locate", &[tab.clone(), locator.clone()], &found);
        t.after("locate", &[tab, locator], &found);
        assert_eq!(t.calls(), 3);
        t.before("evaluate", &[json!("t1"), json!({ "expression": "1" })])
            .unwrap();
        let proven = t.proven("return 1".to_owned(), vec!["who".to_owned()]);
        assert_eq!(proven.typed_secret.as_deref(), Some("Password"));
        assert!(proven.ran_page_script);
        assert_eq!(proven.site.as_deref(), Some(SITE));
        assert_eq!(proven.starts_at.as_deref(), Some("/r/x/login"));
        assert_eq!(proven.targets.len(), 1, "the same locator is kept once");
    }

    #[test]
    fn a_replay_keeps_to_its_rules() {
        let target = Target {
            locator: serde_json::from_value(json!({ "role": "button", "name": "Save" })).unwrap(),
            seen: "button \"Save\" [e9] in row \"#4014\"".to_owned(),
        };
        let mut t = Trace::new(
            Mode::Replay {
                site: SITE.to_owned(),
                targets: vec![target],
            },
            Some(json!("t1")),
            None,
        );
        let tab = json!("t1");
        t.after("snapshot", std::slice::from_ref(&tab), &snapshot());
        let err = t
            .before("typeText", &[tab.clone(), json!("e3"), json!("x")])
            .unwrap_err();
        assert!(err.contains("never type into \"Password\""), "{err}");
        t.before("typeText", &[tab.clone(), json!("e2"), json!("x")])
            .unwrap();
        assert!(t.before("takeTab", std::slice::from_ref(&tab)).is_err());
        let err = t
            .before("evaluate", &[tab.clone(), json!({ "expression": "1" })])
            .unwrap_err();
        assert!(err.contains("cannot run page JavaScript"), "{err}");
        assert!(
            t.before("navigate", &[tab.clone(), json!("https://evil.com/")])
                .is_err()
        );
        assert!(
            t.before("navigate", &[tab.clone(), json!("evil.com")])
                .is_err()
        );
        t.before("navigate", &[tab.clone(), json!("./page-2.html")])
            .unwrap();
        t.before("navigate", &[tab, json!("http://127.0.0.1:8740/r/y/")])
            .unwrap();
        let want: Locator =
            serde_json::from_value(json!({ "role": "button", "name": "Delete" })).unwrap();
        assert_eq!(t.seen_for(&want), None);
        let want: Locator =
            serde_json::from_value(json!({ "role": "button", "name": "Save", "near": "4015" }))
                .unwrap();
        assert!(t.seen_for(&want).unwrap().contains("#4014"));
    }
}
