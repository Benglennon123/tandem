//! The `execute` tool. Built only with the `code-mode` feature.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use tandem_codemode::{HostRequest, Limits, Outcome};

use super::progress::Progress;
use super::{BINDINGS, MAX_RESULT_BYTES, api};
use crate::TandemServer;

/// Arguments for `execute`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub(crate) struct ExecuteArgs {
    /// JavaScript. The body of an async function: `return` the value you want back.
    pub code: String,
}

#[tool_router(router = code_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(description = concat!(
        "Run JavaScript against the `tandem` API in a sandbox. Use it for work that takes \
         several steps, such as open, navigate, snapshot, find and click, in one call. The \
         code is the body of an async function. `return` a JSON value to get it back, and \
         `console.log` lines come back too. Nothing else leaves the sandbox, so filter large \
         results such as snapshots in code, for example with `tandem.find`, and return only \
         what you need. To look at a page first, return `snapshot(tab).text`. For many \
         pages or rows, loop in one run: each action waits for the page to settle, so no \
         sleeps are needed. API calls are synchronous and `await` works on them. A failed \
         call throws an Error that says why. When a run fails, its error quotes your line \
         and counts the calls that ran first, and logs still come back, so log progress in \
         long loops. There is no fetch, timers, require or file system, and each run \
         starts fresh. Limits: 60 s, 128 MB of heap, 64 KB of returned JSON.\n\n```ts\n",
        include_str!("api.d.ts"),
        "```"
    ))]
    async fn execute(
        &self,
        Parameters(args): Parameters<ExecuteArgs>,
    ) -> Result<CallToolResult, McpError> {
        let agent = self.agent();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tandem_codemode::spawn(args.code, BINDINGS, Limits::default(), tx)
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        let mut progress = Progress::default();
        while let Some(message) = rx.recv().await {
            match message {
                HostRequest::Call(call) => {
                    progress.record(&call.op);
                    let answer = api::dispatch(self.broker(), agent, &call.op, &call.args).await;
                    // The code may have hit its time limit and stopped waiting.
                    let _ = call.reply.send(answer);
                }
                HostRequest::Done(outcome) => {
                    let outcome =
                        outcome.map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    let calls = progress.total();
                    tracing::info!(%agent, calls, ok = outcome.result.is_ok(), "code mode run");
                    return Ok(render(outcome, &progress));
                }
            }
        }
        Err(McpError::internal_error(
            "code mode thread ended early",
            None,
        ))
    }
}

/// The tool result for one run: the value and logs, or the error, what ran before it,
/// and logs.
fn render(outcome: Outcome, progress: &Progress) -> CallToolResult {
    let Outcome { result, logs } = outcome;
    let result = result.and_then(|value| {
        let size = serde_json::to_string(&value).map_or(0, |s| s.len());
        if size > MAX_RESULT_BYTES {
            Err(format!(
                "the return value is {} KB, over the {} KB limit. Return less, for example \
                 with tandem.find",
                size.div_ceil(1024),
                MAX_RESULT_BYTES / 1024
            ))
        } else {
            Ok(value)
        }
    });
    let mut body = match &result {
        Ok(value) => json!({ "result": value }),
        Err(message) => {
            let ran = progress.summary();
            let error = if ran.is_empty() {
                message.clone()
            } else {
                format!("{message}. {ran}")
            };
            json!({ "error": error })
        }
    };
    if !logs.is_empty()
        && let Value::Object(map) = &mut body
    {
        map.insert("logs".into(), json!(logs));
    }
    let content = vec![ContentBlock::text(body.to_string())];
    match result {
        Ok(_) => CallToolResult::success(content),
        Err(_) => CallToolResult::error(content),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(result: &CallToolResult) -> String {
        serde_json::to_value(result).unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn results_and_logs_render_as_json() {
        let ok = render(
            Outcome {
                result: Ok(json!([1, 2])),
                logs: vec!["hi".into()],
            },
            &Progress::default(),
        );
        assert_eq!(ok.is_error, Some(false));
        assert_eq!(text(&ok), r#"{"logs":["hi"],"result":[1,2]}"#);

        let err = render(
            Outcome {
                result: Err("boom".into()),
                logs: vec![],
            },
            &Progress::default(),
        );
        assert_eq!(err.is_error, Some(true));
        assert_eq!(text(&err), r#"{"error":"boom"}"#);

        let mut progress = Progress::default();
        progress.record("click");
        let err = render(
            Outcome {
                result: Err("click: stale ref e4".into()),
                logs: vec![],
            },
            &progress,
        );
        assert_eq!(
            text(&err),
            r#"{"error":"click: stale ref e4. It made 1 tandem call before it stopped: click 1."}"#
        );
    }

    #[test]
    fn oversized_results_ask_for_less() {
        let big = render(
            Outcome {
                result: Ok(json!("x".repeat(MAX_RESULT_BYTES))),
                logs: vec![],
            },
            &Progress::default(),
        );
        assert_eq!(big.is_error, Some(true));
        assert!(text(&big).contains("over the 64 KB limit"));
    }

    #[test]
    fn the_description_states_the_real_limits() {
        let limits = Limits::default();
        let tools = TandemServer::code_router().list_all();
        let description = tools[0].description.as_deref().unwrap();
        assert!(description.contains(&format!("{} s", limits.time.as_secs())));
        assert!(description.contains(&format!("{} MB", limits.heap_bytes / (1024 * 1024))));
        assert!(description.contains(&format!("{} KB", MAX_RESULT_BYTES / 1024)));
        assert!(description.contains("declare const tandem"));
    }
}
