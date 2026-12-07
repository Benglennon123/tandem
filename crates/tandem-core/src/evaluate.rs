//! Page JavaScript an agent runs with `tandem.evaluate`. It has no guard rails yet:
//! see `docs/architecture/agents.md`, page JavaScript.
//!
//! The script runs in the page's main frame, in the page's own world, with the page's
//! rights. Its answer comes back as JSON.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most JSON an answer may hold. A bigger one fails, so the agent returns less.
pub const MAX_ANSWER_BYTES: usize = 256 * 1024;

/// How long a script may run, promises included, before it fails.
pub const TIMEOUT_MS: u32 = 10_000;

/// What the agent's script hands the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Script {
    /// A function's source, called with the arguments.
    Function(String),
    /// An expression, such as `document.title`. It takes no arguments.
    Expression(String),
}

/// One script to run in a page, and the JSON arguments for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evaluate {
    /// The function or expression.
    pub script: Script,
    /// Arguments for a function, as JSON.
    #[serde(default)]
    pub args: Vec<Value>,
}

impl Evaluate {
    /// A script, checked: not empty, and arguments only for a function.
    ///
    /// # Errors
    /// A one-line message for the agent.
    pub fn new(script: Script, args: Vec<Value>) -> Result<Self, String> {
        let source = match &script {
            Script::Function(s) | Script::Expression(s) => s,
        };
        if source.trim().is_empty() {
            return Err("pass a function or an expression".to_owned());
        }
        if matches!(script, Script::Expression(_)) && !args.is_empty() {
            return Err("arguments need a function, not a string".to_owned());
        }
        Ok(Self { script, args })
    }

    /// The JavaScript for the page to run. A function is called with its arguments,
    /// and a promise it returns is awaited by the engine.
    #[must_use]
    pub fn expression(&self) -> String {
        match &self.script {
            Script::Function(source) => {
                let args = Value::Array(self.args.clone());
                format!("({source})(...{args})")
            }
            Script::Expression(source) => source.clone(),
        }
    }
}

/// Checks an answer's size against [`MAX_ANSWER_BYTES`].
///
/// # Errors
/// A one-line message saying how big it was.
pub fn check_answer(answer: &Value) -> Result<(), String> {
    let bytes = answer.to_string().len();
    if bytes > MAX_ANSWER_BYTES {
        return Err(format!(
            "the answer is {} KB, over {} KB: return less",
            bytes / 1024,
            MAX_ANSWER_BYTES / 1024
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_function_is_called_with_its_arguments() {
        let script = Script::Function("(a, b) => a + b.n".to_owned());
        let e = Evaluate::new(script, vec![json!(1), json!({ "n": "x\"y" })]).unwrap();
        assert_eq!(
            e.expression(),
            r#"((a, b) => a + b.n)(...[1,{"n":"x\"y"}])"#
        );
        let e = Evaluate::new(Script::Expression("document.title".to_owned()), vec![]).unwrap();
        assert_eq!(e.expression(), "document.title");
    }

    #[test]
    fn bad_scripts_and_big_answers_fail() {
        assert!(Evaluate::new(Script::Function(" ".to_owned()), vec![]).is_err());
        let with_args = Evaluate::new(Script::Expression("1".to_owned()), vec![json!(1)]);
        assert!(with_args.is_err());
        assert!(check_answer(&json!({ "rows": [1, 2, 3] })).is_ok());
        let big = json!("x".repeat(MAX_ANSWER_BYTES));
        assert!(
            check_answer(&big)
                .unwrap_err()
                .starts_with("the answer is 256 KB")
        );
    }
}
