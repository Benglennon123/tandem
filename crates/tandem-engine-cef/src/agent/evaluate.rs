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
            self.blocked().await?;
            let devtools = self.devtools().await?;
            let events = devtools.events()?;
            let call = devtools.call("Runtime.evaluate", super::params(&script));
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
                Ok(Some(reply)) => super::answer(&reply),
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
