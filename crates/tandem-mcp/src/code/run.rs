//! One code mode run, shared by `execute` and `run_recipe`: the script with its
//! globals, each call checked and recorded by a [`Trace`]. Built only with `code-mode`.

use rmcp::ErrorData as McpError;
use serde_json::{Map, Value, json};
use tandem_broker::Broker;
use tandem_codemode::{HostCall, HostRequest, Limits, Outcome};
use tandem_core::{AgentId, TabId};
use tandem_recipes::{Locator, Mode, Trace};

use super::bytes::CallBytes;
use super::progress::Progress;
use super::{BINDINGS, api, target};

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

/// Runs `code` as `agent` and returns how it ended, what it did, what each call
/// returned, for [`super::bytes`], and its calls by op, for usage telemetry.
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
) -> Result<(Outcome, Trace, CallBytes, Vec<(&'static str, u32)>), McpError> {
    let url = globals.tab.and_then(|tab| {
        let info = broker.tabs(agent).into_iter().find(|t| t.id == tab)?;
        info.url.map(String::from)
    });
    let mut trace = Trace::new(mode, globals.tab.map(|t| json!(t)), url);
    // A tab the run is given is the one a call that leaves its tab out works in.
    if let Some(tab) = globals.tab {
        broker.use_tab(agent, tab);
    }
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
                let HostCall {
                    op,
                    mut args,
                    reply,
                } = call;
                progress.record(&op);
                let answer = async {
                    target::fill_tab(broker, agent, &op, &mut args).await?;
                    // A `{ role, name }` where a ref goes is found first, with a locate the
                    // trace records as if the script had called it.
                    for i in target::queries(&op, &args) {
                        let query = vec![args[0].clone(), args[i].clone()];
                        let found = answer(broker, agent, &mut trace, "locate", &query).await;
                        bytes.record("locate", &found);
                        let found = found.map_err(|e| format!("{op}: {e}"))?;
                        args[i] = found["ref"].clone();
                    }
                    answer(broker, agent, &mut trace, &op, &args).await
                };
                let answer = tokio::time::timeout_at(deadline, answer)
                    .await
                    .unwrap_or_else(|_| {
                        tracing::warn!(%agent, %op, "code mode call ran past the limit");
                        Err(format!("{op}: still running at the time limit"))
                    });
                bytes.record(&op, &answer);
                // The code may have hit its time limit and stopped waiting.
                let _ = reply.send(answer);
            }
            HostRequest::Done(outcome) => {
                let mut outcome =
                    outcome.map_err(|e| McpError::internal_error(e.to_string(), None))?;
                // A failed run says what it did first, since none of its work comes back.
                outcome.result = outcome.result.map_err(|e| progress.after(&e));
                return Ok((outcome, trace, bytes, progress.by_op()));
            }
        }
    }
    Err(McpError::internal_error(
        "code mode thread ended early",
        None,
    ))
}

/// One call, checked and recorded by `trace`.
async fn answer(
    broker: &Broker,
    agent: AgentId,
    trace: &mut Trace,
    op: &str,
    args: &[Value],
) -> Result<Value, String> {
    trace.before(op, args)?;
    let answer = if op == "locate" {
        let seen = args
            .get(1)
            .and_then(|l| serde_json::from_value::<Locator>(l.clone()).ok())
            .and_then(|l| trace.seen_for(&l).map(str::to_owned));
        api::locate(broker, agent, args, seen.as_deref()).await
    } else {
        api::dispatch(broker, agent, op, args).await
    };
    if let Ok(value) = &answer {
        trace.after(op, args, value);
    }
    answer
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
