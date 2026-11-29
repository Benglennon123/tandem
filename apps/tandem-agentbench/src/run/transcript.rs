//! Reading Claude Code's `stream-json` output into what a task run cost.
//!
//! The driver prints one JSON object per line. Assistant messages carry `tool_use`
//! blocks, user messages carry their `tool_result` blocks, and the last line is the
//! `result` with token usage, turns and the final text. [`Transcript::push`] takes the
//! lines one by one, so the runner can react while the agent works.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

/// One tool call and what it returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolCall {
    /// The tool's name without the `mcp__<server>__` prefix.
    pub name: String,
    /// The bytes of text the tool returned to the model.
    pub result_bytes: usize,
    /// The error's kind, if the tool failed.
    pub error: Option<String>,
}

/// Everything the runner keeps from one driver run.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Transcript {
    /// The model the driver reported.
    pub model: Option<String>,
    /// The tool calls, in order. A call with no result yet has `result_bytes` 0.
    pub calls: Vec<ToolCall>,
    /// The agent's final text.
    pub final_text: Option<String>,
    /// Input tokens, counting cache reads and writes.
    pub tokens_in: u64,
    /// Output tokens.
    pub tokens_out: u64,
    /// Agent turns, as the driver counted them.
    pub turns: u32,
    /// The driver's own run time.
    pub duration_ms: u64,
    /// What the run cost by the driver's price list.
    pub cost_usd: f64,
    /// Why the run ended, such as `success` or `error_max_turns`.
    pub stop: Option<String>,
    /// How many messages the agent and its tools have sent. Status lines, such as rate
    /// limit notices, do not count, so a hung tool call stops this from growing.
    #[serde(skip)]
    pub messages: usize,
    #[serde(skip)]
    pending: BTreeMap<String, usize>,
}

impl Transcript {
    /// Takes one line of the driver's output. Lines that are not JSON are ignored.
    /// Returns the name of each tool call the line started, so the runner can react.
    pub fn push_line(&mut self, line: &str) -> Vec<String> {
        match serde_json::from_str::<Value>(line.trim()) {
            Ok(value) => self.push(&value),
            Err(_) => Vec::new(),
        }
    }

    /// Takes one event of the driver's output. Returns the tools it started.
    pub fn push(&mut self, event: &Value) -> Vec<String> {
        let mut started = Vec::new();
        let kind = event.get("type").and_then(Value::as_str);
        if matches!(kind, Some("assistant" | "user" | "result")) {
            self.messages += 1;
        }
        match kind {
            Some("system") if event.get("subtype").and_then(Value::as_str) == Some("init") => {
                self.model = text(event, "model");
            }
            Some("assistant") => {
                for block in content(event) {
                    if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                        continue;
                    }
                    let name = short_name(&text(block, "name").unwrap_or_default());
                    if let Some(id) = text(block, "id") {
                        self.pending.insert(id, self.calls.len());
                    }
                    self.calls.push(ToolCall {
                        name: name.clone(),
                        result_bytes: 0,
                        error: None,
                    });
                    started.push(name);
                }
            }
            Some("user") => {
                for block in content(event) {
                    if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                        continue;
                    }
                    let Some(index) =
                        text(block, "tool_use_id").and_then(|id| self.pending.remove(&id))
                    else {
                        continue;
                    };
                    let body = result_text(block.get("content"));
                    let failed = block.get("is_error").and_then(Value::as_bool) == Some(true);
                    if let Some(call) = self.calls.get_mut(index) {
                        call.result_bytes = body.len();
                        call.error = failed.then(|| error_kind(&body));
                    }
                }
            }
            Some("result") => {
                self.final_text = text(event, "result");
                self.stop = text(event, "subtype");
                self.turns = number(event, "num_turns") as u32;
                self.duration_ms = number(event, "duration_ms");
                self.cost_usd = event
                    .get("total_cost_usd")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                if let Some(usage) = event.get("usage") {
                    self.tokens_in = [
                        "input_tokens",
                        "cache_creation_input_tokens",
                        "cache_read_input_tokens",
                    ]
                    .iter()
                    .map(|key| number(usage, key))
                    .sum();
                    self.tokens_out = number(usage, "output_tokens");
                }
            }
            _ => {}
        }
        started
    }

    /// Whether the driver sent its final `result`.
    pub fn finished(&self) -> bool {
        self.stop.is_some()
    }

    /// Bytes of every tool result, and the largest one. Some harnesses return a page
    /// snapshot with every action, so every result counts as page text.
    pub fn snapshot_bytes(&self) -> (usize, usize) {
        let total = self.calls.iter().map(|c| c.result_bytes).sum();
        let max = self.calls.iter().map(|c| c.result_bytes).max().unwrap_or(0);
        (total, max)
    }

    /// Tool errors counted by kind.
    pub fn errors(&self) -> BTreeMap<String, u32> {
        let mut out = BTreeMap::new();
        for kind in self.calls.iter().filter_map(|c| c.error.as_ref()) {
            *out.entry(kind.clone()).or_insert(0) += 1;
        }
        out
    }
}

fn content(event: &Value) -> &[Value] {
    event
        .pointer("/message/content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// `mcp__tandem__click` becomes `click`. Built-in tool names stay as they are.
fn short_name(name: &str) -> String {
    match name.strip_prefix("mcp__") {
        Some(rest) => rest
            .split_once("__")
            .map_or(rest, |(_, tool)| tool)
            .to_owned(),
        None => name.to_owned(),
    }
}

/// The text of a tool result, which is a string or a list of content blocks.
fn result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(body)) => body.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// A short name for an error: its first line up to the first `:` or `.`, at most 48
/// characters, so the same failure on different pages counts as one kind.
pub fn error_kind(body: &str) -> String {
    // Code mode answers `{"error": "op: reason"}`. Its kind keeps the op and the reason.
    let inner = serde_json::from_str::<Value>(body.trim())
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned));
    if let Some(inner) = inner {
        let line = inner.trim().trim_start_matches("Error:").trim();
        let line = line.lines().next().unwrap_or_default();
        let cut = line.find(['.', '(']).unwrap_or(line.len());
        let kind: String = line[..cut].trim().chars().take(64).collect();
        return if kind.is_empty() {
            "error".to_owned()
        } else {
            kind
        };
    }
    let line = body
        .trim()
        .trim_start_matches("Error:")
        .trim()
        .lines()
        .next()
        .unwrap_or_default();
    let cut = line.find([':', '.', '(']).unwrap_or(line.len());
    let kind: String = line[..cut].trim().chars().take(48).collect();
    if kind.is_empty() {
        "error".to_owned()
    } else {
        kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool_use(id: &str, name: &str) -> Value {
        json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "looking"},
            {"type": "tool_use", "id": id, "name": name, "input": {}}
        ]}})
    }

    fn tool_result(id: &str, content: Value, is_error: bool) -> Value {
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": content, "is_error": is_error}
        ]}})
    }

    #[test]
    fn reads_calls_results_and_the_final_result() {
        let mut t = Transcript::default();
        t.push(&json!({"type": "system", "subtype": "init", "model": "claude-opus-5-5"}));
        assert_eq!(
            t.push(&tool_use("a", "mcp__tandem__snapshot")),
            vec!["snapshot"]
        );
        t.push(&tool_result("a", json!("button \"Go\" [e1]"), false));
        t.push(&tool_use("b", "mcp__playwright__browser_click"));
        t.push(&tool_result(
            "b",
            json!([{"type": "text", "text": "Error: StaleRef: e9 is gone"}]),
            true,
        ));
        assert!(!t.finished());
        t.push_line(
            r#"{"type":"result","subtype":"success","result":"answer: 42","num_turns":3,"duration_ms":900,"total_cost_usd":0.5,
               "usage":{"input_tokens":10,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000,"output_tokens":7}}"#,
        );
        assert!(t.finished());
        assert_eq!(t.messages, 5);
        assert_eq!(t.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(t.calls[0].name, "snapshot");
        assert_eq!(t.calls[1].name, "browser_click");
        assert_eq!(t.snapshot_bytes(), (16 + 27, 27));
        assert_eq!(t.errors(), BTreeMap::from([("StaleRef".to_owned(), 1)]));
        assert_eq!(t.final_text.as_deref(), Some("answer: 42"));
        assert_eq!((t.tokens_in, t.tokens_out, t.turns), (1110, 7, 3));
        assert_eq!(t.stop.as_deref(), Some("success"));
    }

    #[test]
    fn ignores_noise_and_unknown_results() {
        let mut t = Transcript::default();
        assert!(t.push_line("zoxide: not json").is_empty());
        t.push(&tool_result("nobody", json!("x"), true));
        assert!(t.calls.is_empty());
    }

    #[test]
    fn error_kinds_are_short_and_stable() {
        assert_eq!(error_kind("Error: Paused: the human has the tab"), "Paused");
        assert_eq!(
            error_kind("engine does not support click. Try"),
            "engine does not support click"
        );
        assert_eq!(error_kind(""), "error");
        assert_eq!(
            error_kind(r#"{"error":"Error: click: stale ref e4. Snapshot again","logs":[]}"#),
            "click: stale ref e4"
        );
    }
}
