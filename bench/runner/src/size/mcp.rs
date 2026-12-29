//! A minimal MCP client over the bundle's `tandem-mcp --no-launch` bridge.
//!
//! It speaks newline-delimited JSON-RPC on the bridge's stdio, as Claude Code does, so
//! the size check sees exactly the text an agent would.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::error::AgentbenchError;

/// How long one tool call may take.
const CALL_WITHIN: Duration = Duration::from_secs(90);

/// The progress token of every call.
const PROGRESS: &str = "size";

/// One tool call's answer, as the model would read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The text blocks, joined by newlines.
    pub text: String,
    /// Whether the tool reported an error.
    pub is_error: bool,
}

/// A connected client.
pub struct Client {
    child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

impl Client {
    /// Starts the bridge in `app` against `socket` and completes the handshake.
    pub async fn connect(app: &Path, socket: &Path) -> Result<Self, AgentbenchError> {
        let bin = app.join("Contents/MacOS/tandem-mcp");
        let mut child = Command::new(&bin)
            .arg("--no-launch")
            .env("TANDEM_SOCKET", socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|source| AgentbenchError::Io { path: bin, source })?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(fail("the MCP bridge has no stdio"));
        };
        let mut client = Self {
            child,
            stdin,
            lines: BufReader::new(stdout).lines(),
            next_id: 1,
        };
        client
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "tandem-agentbench", "version": "0" },
                }),
            )
            .await?;
        client
            .send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await?;
        Ok(client)
    }

    /// Runs `code` with `execute`, with `params` as its inputs.
    pub async fn execute(
        &mut self,
        code: &str,
        params: Map<String, Value>,
    ) -> Result<Answer, AgentbenchError> {
        let result = self
            .request(
                "tools/call",
                // The token asks for the beats a call sends while it waits on the human.
                json!({
                    "name": "execute",
                    "arguments": { "code": code, "params": params },
                    "_meta": { "progressToken": PROGRESS },
                }),
            )
            .await?;
        Ok(answer(&result))
    }

    /// Closes the bridge.
    pub async fn close(mut self) {
        drop(self.stdin);
        if tokio::time::timeout(Duration::from_secs(5), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, AgentbenchError> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        let read = async {
            loop {
                let line = self
                    .lines
                    .next_line()
                    .await
                    .map_err(|e| fail(&format!("reading the MCP bridge: {e}")))?
                    .ok_or_else(|| fail("the MCP bridge closed"))?;
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if let Some(waits) = waiting(&msg) {
                    return Ok(Err(waits));
                }
                if msg.get("id").and_then(Value::as_u64) != Some(id) {
                    continue;
                }
                if let Some(err) = msg.get("error") {
                    return Err(fail(&format!("{method} failed: {err}")));
                }
                return Ok(Ok(msg.get("result").cloned().unwrap_or(Value::Null)));
            }
        };
        let read = tokio::time::timeout(CALL_WITHIN, read)
            .await
            .map_err(|_| fail(&format!("{method} took over {}s", CALL_WITHIN.as_secs())))??;
        match read {
            Ok(result) => Ok(result),
            Err(waits) => {
                // Nobody will answer. Free the app for the next script.
                self.send(&json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/cancelled",
                    "params": { "requestId": id, "reason": waits },
                }))
                .await?;
                Ok(json!({ "isError": true, "content": [{ "type": "text", "text": waits }] }))
            }
        }
    }

    async fn send(&mut self, msg: &Value) -> Result<(), AgentbenchError> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| fail(&format!("writing to the MCP bridge: {e}")))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| fail(&format!("writing to the MCP bridge: {e}")))
    }
}

/// What a call waits on, when `msg` is the beat it sends while it waits on the human.
/// Nothing else in tandem sends progress.
fn waiting(msg: &Value) -> Option<String> {
    if msg.get("method").and_then(Value::as_str) != Some("notifications/progress") {
        return None;
    }
    let message = msg.pointer("/params/message").and_then(Value::as_str);
    Some(format!(
        "stopped to ask the human: {}",
        message.unwrap_or("no message")
    ))
}

/// The text a `tools/call` result shows the model: its text blocks, joined by newlines,
/// as the runner's transcript counts them.
pub fn answer(result: &Value) -> Answer {
    let text = result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    Answer {
        text,
        is_error: result.get("isError").and_then(Value::as_bool) == Some(true),
    }
}

fn fail(reason: &str) -> AgentbenchError {
    AgentbenchError::Runner(reason.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beat_means_the_call_waits_on_the_human() {
        let beat = json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": { "progressToken": PROGRESS, "progress": 1.0, "message": "waiting for the human to approve" },
        });
        assert_eq!(
            waiting(&beat).unwrap(),
            "stopped to ask the human: waiting for the human to approve"
        );
        assert!(waiting(&json!({ "id": 2, "result": {} })).is_none());
        assert!(waiting(&json!({ "method": "notifications/message" })).is_none());
    }

    #[test]
    fn an_answer_joins_its_text_blocks() {
        let result = json!({"content": [
            {"type": "text", "text": "{\"result\":1}"},
            {"type": "image", "data": "AAAA"},
            {"type": "text", "text": "more"}
        ], "isError": false});
        assert_eq!(
            answer(&result),
            Answer {
                text: "{\"result\":1}\nmore".to_owned(),
                is_error: false
            }
        );
        assert!(answer(&json!({"content": [], "isError": true})).is_error);
    }
}
