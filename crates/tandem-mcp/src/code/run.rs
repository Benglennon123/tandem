//! One code mode run, shared by `execute` and `run_recipe`: the script with its
//! globals, each call checked and recorded by a [`Trace`]. Built only with `code-mode`.

use rmcp::ErrorData as McpError;
use serde_json::{Map, Value, json};
use tandem_broker::Broker;
use tandem_codemode::{HostRequest, Limits, Outcome};
use tandem_core::{AgentId, TabId};
use tandem_recipes::{Locator, Mode, Trace};

use super::bytes::CallBytes;
use super::progress::Progress;
use super::{BINDINGS, api};

/// How long past the script's limit a host call may run before it is dropped.
const CALL_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// The globals a run starts with.
#[derive(Debug, Default)]
pub(crate) struct Globals {
    /// `params`: the inputs.
    pub params: Option<Map<String, Value>>,
    /// `tab`: the tab to work in.
    pub tab: Option<TabId>,
}

impl Globals {
    /// The lines that set the globals, put before the script. Empty when there are none,
    /// so a plain `execute` runs exactly what the agent sent.
    fn prelude(&self) -> String {
        let mut out = String::new();
        if let Some(params) = &self.params {
            out.push_str(&format!(
                "globalThis.params = Object.freeze({});\n",
                Value::Object(params.clone())
            ));
        }
        if let Some(tab) = self.tab {
            out.push_str(&format!("globalThis.tab = {};\n", json!(tab)));
        }
        out
    }
}

/// Runs `code` as `agent` and returns how it ended, what it did and what each call
/// returned, for [`super::bytes`].
///
/// # Errors
/// An internal error when the run cannot start or its thread ends early. Errors in the
/// code come back in the outcome.
pub(crate) async fn run(
    broker: &Broker,
    agent: AgentId,
    code: &str,
    globals: Globals,
    mode: Mode,
) -> Result<(Outcome, Trace, CallBytes), McpError> {
    let url = globals.tab.and_then(|tab| {
        let info = broker.tabs(agent).into_iter().find(|t| t.id == tab)?;
        info.url.map(String::from)
    });
    let mut trace = Trace::new(mode, globals.tab.map(|t| json!(t)), url);
    let script = format!("{}{code}", globals.prelude());
    let limits = Limits::default();
    // A call still running at the run's limit is dropped, so a page that never
    // settles cannot hold the tool open after the script has stopped.
    let deadline = tokio::time::Instant::now() + limits.time + CALL_GRACE;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    tandem_codemode::spawn(script, BINDINGS, limits, tx)
        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
    let mut progress = Progress::default();
    let mut bytes = CallBytes::default();
    while let Some(message) = rx.recv().await {
        match message {
            HostRequest::Call(call) => {
                progress.record(&call.op);
                let answer = match trace.before(&call.op, &call.args) {
                    Err(refused) => Err(refused),
                    Ok(()) => {
                        let seen = (call.op == "locate")
                            .then(|| call.args.get(1))
                            .flatten()
                            .and_then(|l| serde_json::from_value::<Locator>(l.clone()).ok())
                            .and_then(|l| trace.seen_for(&l).map(str::to_owned));
                        let answer = async {
                            if call.op == "locate" {
                                api::locate(broker, agent, &call.args, seen.as_deref()).await
                            } else {
                                api::dispatch(broker, agent, &call.op, &call.args).await
                            }
                        };
                        tokio::time::timeout_at(deadline, answer)
                            .await
                            .unwrap_or_else(|_| {
                                tracing::warn!(%agent, op = %call.op, "code mode call ran past the limit");
                                Err(format!("{}: still running at the time limit", call.op))
                            })
                    }
                };
                if let Ok(value) = &answer {
                    trace.after(&call.op, &call.args, value);
                }
                bytes.record(&call.op, &answer);
                // The code may have hit its time limit and stopped waiting.
                let _ = call.reply.send(answer);
            }
            HostRequest::Done(outcome) => {
                let mut outcome =
                    outcome.map_err(|e| McpError::internal_error(e.to_string(), None))?;
                // A failed run says what it did first, since none of its work comes back.
                outcome.result = outcome.result.map_err(|e| progress.after(&e));
                return Ok((outcome, trace, bytes));
            }
        }
    }
    Err(McpError::internal_error(
        "code mode thread ended early",
        None,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globals_are_set_only_when_given() {
        assert_eq!(Globals::default().prelude(), "");
        let mut params = Map::new();
        params.insert("who".to_owned(), json!("Hana Kim"));
        let tab = TabId::new();
        let prelude = Globals {
            params: Some(params),
            tab: Some(tab),
        }
        .prelude();
        assert!(
            prelude.starts_with("globalThis.params = Object.freeze({\"who\":\"Hana Kim\"});\n")
        );
        assert!(prelude.ends_with(&format!("globalThis.tab = \"{tab}\";\n")));
    }
}
