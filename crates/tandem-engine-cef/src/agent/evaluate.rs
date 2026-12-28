//! Page JavaScript an agent runs with `tandem.evaluate`, through `Runtime.evaluate` in
//! the main frame's own world.

use serde_json::{Value, json};
use tandem_core::Evaluate;
use tandem_core::evaluate::TIMEOUT_MS;
use tandem_engine::EngineError;

use super::pointer::reply;

/// The `Runtime.evaluate` parameters for `script`. The answer comes back by value, a
/// promise is awaited, and the script counts as a user gesture, as a click would.
pub(crate) fn params(script: &Evaluate) -> Value {
    json!({
        "expression": script.expression(),
        "returnByValue": true,
        "awaitPromise": true,
        "userGesture": true,
        "timeout": TIMEOUT_MS,
    })
}

/// The `Runtime.evaluate` parameters for `script` run only as far as it reads. V8 stops
/// it, past any `catch`, at the first thing that could have a side effect. A block
/// keeps its `const`s from staying in the page, where a second run would trip on them.
///
/// No promise is awaited: V8 counts awaiting as a side effect, and would refuse every
/// script.
pub(crate) fn read_params(script: &Evaluate) -> Value {
    json!({
        "expression": format!("{{{}\n}}", script.expression()),
        "returnByValue": true,
        "throwOnSideEffect": true,
        "timeout": TIMEOUT_MS,
    })
}

/// What V8 throws when a script run with [`read_params`] did more than read.
const SIDE_EFFECT: &str = "EvalError: Possible side-effect in debug-evaluate";

/// The answer of a script run with [`read_params`], or `None` when it did more than
/// read. An empty object may be a promise, which looks the same by value, so it counts
/// as more.
pub(crate) fn read_answer(reply: &Value) -> Result<Option<Value>, EngineError> {
    match reply::returned(reply) {
        Err(e) if e.starts_with(SIDE_EFFECT) => Ok(None),
        Ok(Value::Object(o)) if o.is_empty() => Ok(None),
        _ => answer(reply).map(Some),
    }
}

/// The answer in a `Runtime.evaluate` reply, or the page's error in one line.
pub(crate) fn answer(reply: &Value) -> Result<Value, EngineError> {
    reply::returned(reply).map_err(|e| EngineError::Script(format!("the page threw: {e}")))
}

#[cfg(all(feature = "cef", target_os = "macos"))]
mod run {
    use std::time::{Duration, Instant};

    use serde_json::Value;
    use tandem_core::Evaluate;
    use tandem_core::evaluate::TIMEOUT_MS;
    use tandem_engine::EngineError;

    use super::super::page::AgentPage;

    /// Extra time past the script's own timeout, for DevTools to answer.
    const GRACE: Duration = Duration::from_secs(1);

    fn timed_out() -> EngineError {
        EngineError::Timeout(format!("the script, {} s at most", TIMEOUT_MS / 1000))
    }

    impl AgentPage {
        /// Runs `script` in the page. Fails at once if a dialog is open, and with the
        /// dialog's line if the script opens one.
        pub(crate) async fn run_script(&mut self, script: Evaluate) -> Result<Value, EngineError> {
            let reply = self.evaluate_with(super::params(&script)).await?;
            super::answer(&reply)
        }

        /// Runs `script` only as far as it reads. `None` when it tried to do more.
        pub(crate) async fn read_script(
            &mut self,
            script: &Evaluate,
        ) -> Result<Option<Value>, EngineError> {
            let reply = self.evaluate_with(super::read_params(script)).await?;
            super::read_answer(&reply)
        }

        /// The reply to `Runtime.evaluate` with `params`, within the script's timeout.
        async fn evaluate_with(&mut self, params: Value) -> Result<Value, EngineError> {
            self.blocked().await?;
            let devtools = self.devtools().await?;
            let events = devtools.events()?;
            let call = devtools.call("Runtime.evaluate", params);
            let limit = Duration::from_millis(u64::from(TIMEOUT_MS));
            let started = Instant::now();
            let timed = async {
                match tokio::time::timeout(limit + GRACE, call).await {
                    Ok(Ok(reply)) => Ok(reply),
                    // V8 stops a script at its timeout, and DevTools answers with an
                    // internal error.
                    Ok(Err(EngineError::Script(_))) if started.elapsed() >= limit => {
                        Err(timed_out())
                    }
                    Ok(Err(error)) => Err(error),
                    Err(_) => Err(timed_out()),
                }
            };
            match Self::unless_dialog(self.browser.clone(), events, timed).await {
                Ok(Some(reply)) => Ok(reply),
                Ok(None) => {
                    self.blocked().await?;
                    Err(EngineError::Refused("a dialog opened".to_owned()))
                }
                Err(error @ EngineError::Timeout(_)) => {
                    // Stops a script that never yields, so the page answers again.
                    let _ = devtools
                        .call("Runtime.terminateExecution", Value::Null)
                        .await;
                    Err(error)
                }
                Err(error) => Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tandem_core::Script;

    use super::*;

    #[test]
    fn a_script_runs_by_value_and_awaits() {
        let script = Evaluate::new(Script::Function("(n) => n * 2".to_owned()), vec![json!(4)]);
        let p = params(&script.unwrap());
        assert_eq!(p["expression"], "((n) => n * 2)(...[4])");
        assert_eq!(p["returnByValue"], true);
        assert_eq!(p["awaitPromise"], true);
    }

    #[test]
    fn a_read_stops_at_side_effects_and_leaves_nothing() {
        let script = Script::Expression("const t = document.title; t // it".to_owned());
        let p = read_params(&Evaluate::new(script, vec![]).unwrap());
        assert_eq!(p["expression"], "{const t = document.title; t // it\n}");
        assert_eq!(p["throwOnSideEffect"], true);
        assert!(
            p.get("awaitPromise").is_none(),
            "it would refuse every read"
        );
    }

    #[test]
    fn a_read_that_did_more_has_no_answer() {
        let threw = |description: &str| {
            json!({ "result": {}, "exceptionDetails": { "text": "Uncaught",
                "exception": { "description": description } } })
        };
        let title = json!({ "result": { "type": "string", "value": "Hi" } });
        assert_eq!(read_answer(&title).unwrap(), Some(json!("Hi")));
        let refused = threw("EvalError: Possible side-effect in debug-evaluate\n    at <a>:1:1");
        assert_eq!(read_answer(&refused).unwrap(), None);
        let promise = json!({ "result": { "type": "object", "value": {} } });
        assert_eq!(read_answer(&promise).unwrap(), None);
        assert!(read_answer(&threw("TypeError: x is null")).is_err());
    }

    #[test]
    fn answers_and_throws_read_from_the_reply() {
        let ok = json!({ "result": { "type": "object", "value": { "rows": 3 } } });
        assert_eq!(answer(&ok).unwrap(), json!({ "rows": 3 }));
        let none = json!({ "result": { "type": "undefined" } });
        assert_eq!(answer(&none).unwrap(), Value::Null);
        let threw = json!({
            "result": { "type": "object" },
            "exceptionDetails": { "text": "Uncaught", "exception": {
                "description": "TypeError: x is null\n    at <anonymous>:1:3" } }
        });
        let err = answer(&threw).unwrap_err().to_string();
        assert!(
            err.contains("the page threw: TypeError: x is null"),
            "{err}"
        );
        assert!(!err.contains("anonymous"), "{err}");
    }
}
