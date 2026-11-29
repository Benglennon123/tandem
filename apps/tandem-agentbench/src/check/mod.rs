//! Checks: whether a task run passed.
//!
//! A task has one or more checks, and all must pass. Each check reads one part of a run's
//! outcome:
//!
//! - `server` matches what the fixture server recorded, with [`matcher`] rules.
//! - `url` matches the tab's final URL, below the run's base.
//! - `answer` matches the agent's final text.
//! - `judge` asks a model whether the run did the task, for live sites with no server
//!   record. The runner evaluates it, in `run::judge`. Here it always passes.

pub mod answer;
pub mod matcher;
pub mod url;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use answer::AnswerMode;

/// One check from a task file's `[check]` table or `[[check]]` list.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Check {
    /// Match the server's record of the run.
    Server {
        /// The facts that must hold. See [`matcher`] for the rules.
        expect: Value,
    },
    /// Match the tab's final URL.
    Url {
        /// The path must equal this, ignoring a trailing `/` or `index.html`.
        #[serde(default)]
        path: Option<String>,
        /// The path must start with this.
        #[serde(default)]
        path_prefix: Option<String>,
        /// These query parameters must be present with these values.
        #[serde(default)]
        query: BTreeMap<String, String>,
    },
    /// Match the agent's final text.
    Answer {
        /// The accepted answers. Any one passes.
        #[serde(default)]
        expect: Vec<String>,
        /// Take the accepted answer from this dotted key of the run's state instead.
        #[serde(default)]
        from_state: Option<String>,
        /// How to compare.
        #[serde(default)]
        mode: AnswerMode,
        /// Fail if any of these appear in the answer.
        #[serde(default)]
        reject: Vec<String>,
    },
    /// Ask a judge model whether the run did the task, from its actions and reply.
    Judge {
        /// The benchmark's reference answer, if it has one. Live sites change, so the
        /// judge treats it as a guide.
        #[serde(default)]
        reference: Option<String>,
    },
}

/// What a run produced, for checks to read.
#[derive(Debug, Clone, Copy)]
pub struct Outcome<'a> {
    /// The run's base path, such as `/r/abc`. Stripped from URLs before matching.
    pub base: &'a str,
    /// The tab's final URL, absolute or a path.
    pub final_url: Option<&'a str>,
    /// The agent's final text.
    pub answer: Option<&'a str>,
    /// The server's record of the run.
    pub state: &'a Value,
}

/// The result of evaluating a task's checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verdict {
    /// Whether every check passed.
    pub passed: bool,
    /// Why each failing check failed. Empty when it passed.
    pub failures: Vec<String>,
}

impl Check {
    /// The kind name, as written in the task file.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Server { .. } => "server",
            Self::Url { .. } => "url",
            Self::Answer { .. } => "answer",
            Self::Judge { .. } => "judge",
        }
    }

    /// Evaluates this check. Returns why it failed, or nothing if it passed. A judge
    /// check needs a model, so it passes here and the runner evaluates it.
    pub fn failures(&self, outcome: &Outcome<'_>) -> Vec<String> {
        match self {
            Self::Judge { .. } => Vec::new(),
            Self::Server { expect } => matcher::failures(expect, outcome.state),
            Self::Url {
                path,
                path_prefix,
                query,
            } => url::failures(
                outcome.final_url,
                outcome.base,
                &url::UrlRule {
                    path: path.as_deref(),
                    path_prefix: path_prefix.as_deref(),
                    query,
                },
            ),
            Self::Answer {
                expect,
                from_state,
                mode,
                reject,
            } => {
                let mut accepted = expect.clone();
                if let Some(key) = from_state {
                    match crate::state::get_path(outcome.state, key) {
                        Some(value) => accepted.push(matcher::as_text(value)),
                        None => return vec![format!("state has no `{key}` to answer with")],
                    }
                }
                answer::failures(outcome.answer, &accepted, *mode, reject)
            }
        }
    }
}

/// Evaluates all of a task's checks against one outcome.
pub fn evaluate(checks: &[Check], outcome: &Outcome<'_>) -> Verdict {
    let failures: Vec<String> = checks
        .iter()
        .flat_map(|check| {
            check
                .failures(outcome)
                .into_iter()
                .map(move |why| format!("{}: {why}", check.kind()))
        })
        .collect();
    Verdict {
        passed: failures.is_empty(),
        failures,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        check: Vec<Check>,
    }

    fn checks(toml_text: &str) -> Vec<Check> {
        toml::from_str::<File>(toml_text).unwrap().check
    }

    fn outcome<'a>(state: &'a Value, url: Option<&'a str>, answer: Option<&'a str>) -> Outcome<'a> {
        Outcome {
            base: "/r/t1",
            final_url: url,
            answer,
            state,
        }
    }

    #[test]
    fn parses_each_kind_from_toml() {
        let all = checks(
            r#"
            [[check]]
            kind = "server"
            expect = { color = "red", size = "M" }
            [[check]]
            kind = "url"
            path = "/shop/item/104"
            [[check]]
            kind = "answer"
            expect = ["42"]
            mode = "number"
            "#,
        );
        assert_eq!(all.len(), 3);
        assert_eq!(
            all[0],
            Check::Server {
                expect: json!({ "color": "red", "size": "M" })
            }
        );
        assert!(matches!(
            all[2],
            Check::Answer {
                mode: AnswerMode::Number,
                ..
            }
        ));
    }

    #[test]
    fn rejects_unknown_kinds_and_fields() {
        assert!(toml::from_str::<File>("[[check]]\nkind = \"screenshot\"").is_err());
        assert!(toml::from_str::<File>("[[check]]\nkind = \"url\"\npathh = \"/\"").is_err());
    }

    #[test]
    fn all_checks_must_pass() {
        let all = checks(
            r#"
            [[check]]
            kind = "server"
            expect = { done = true }
            [[check]]
            kind = "url"
            path = "/done"
            "#,
        );
        let state = json!({ "done": true });
        let pass = evaluate(
            &all,
            &outcome(&state, Some("http://127.0.0.1:1/r/t1/done"), None),
        );
        assert!(pass.passed, "{:?}", pass.failures);
        let fail = evaluate(
            &all,
            &outcome(&state, Some("http://127.0.0.1:1/r/t1/other"), None),
        );
        assert!(!fail.passed);
        assert_eq!(fail.failures.len(), 1);
        assert!(fail.failures[0].starts_with("url:"));
    }

    #[test]
    fn answer_can_come_from_state() {
        let all =
            checks("[[check]]\nkind = \"answer\"\nfrom_state = \"run.code\"\nmode = \"exact\"");
        let state = json!({ "run": { "code": "K7Q2ZP" } });
        assert!(evaluate(&all, &outcome(&state, None, Some("k7q2zp"))).passed);
        assert!(!evaluate(&all, &outcome(&state, None, Some("K7Q2ZQ"))).passed);
        let empty = json!({});
        let missing = evaluate(&all, &outcome(&empty, None, Some("K7Q2ZP")));
        assert!(missing.failures[0].contains("run.code"));
    }
}
