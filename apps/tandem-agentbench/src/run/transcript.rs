//! Reading Claude Code's `stream-json` output into what a task run cost.
//!
//! The driver prints one JSON object per line. Assistant messages carry `tool_use`
//! blocks, user messages carry their `tool_result` blocks, and the last line is the
//! `result` with token usage, turns and the final text. Each assistant message also
//! carries its own call's usage, which gives the tokens per turn. [`Transcript::push`]
//! takes the lines one by one, so the runner can react while the agent works.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::limit;
use super::usage::{Turn, Usage};

/// One tool call and what it returned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ToolCall {
    /// The tool's name without the `mcp__<server>__` prefix.
    pub name: String,
    /// The model call that made it, an index into `Transcript::turn_usage`.
    pub turn: usize,
    /// Bytes of its input as JSON, as the model wrote it.
    pub input_bytes: usize,
    /// Bytes of its `code` input, for code mode. 0 for other tools.
    pub code_bytes: usize,
    /// The bytes of text the tool returned to the model.
    pub result_bytes: usize,
    /// The error's kind, if the tool failed.
    pub error: Option<String>,
    /// Images the tool returned, such as screenshots.
    pub images: u32,
}

/// Everything the runner keeps from one driver run.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Transcript {
    /// The model the driver reported.
    pub model: Option<String>,
    /// How many tools the driver offered the model, from its init message.
    pub tool_count: usize,
    /// Each model call, in order.
    pub turn_usage: Vec<Turn>,
    /// The main model's usage over the run, from the final result. Exact, where a
    /// turn's output may not be.
    pub usage: Usage,
    /// Tokens the driver spent on other models, such as a small model for titles.
    pub side_tokens: u64,
    /// The main model's thinking tokens, a part of `usage.output`, when the driver
    /// reports them.
    pub thinking: Option<u64>,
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
    /// Why the run ended, such as `success` or `error_max_turns`, or
    /// [`limit::STOP`] when the driver hit a usage limit.
    pub stop: Option<String>,
    /// The driver's usage limit message, when it refused the run for one.
    pub usage_limit: Option<String>,
    /// How many messages the agent and its tools have sent. Status lines, such as rate
    /// limit notices, do not count, so a hung tool call stops this from growing.
    #[serde(skip)]
    pub messages: usize,
    #[serde(skip)]
    pending: BTreeMap<String, usize>,
    /// Tool result bytes and images since the last turn, for the next one.
    #[serde(skip)]
    unread: (usize, u32),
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
        if let Some(limit) = limit::message(event) {
            self.usage_limit.get_or_insert(limit);
        }
        match kind {
            Some("system") if event.get("subtype").and_then(Value::as_str) == Some("init") => {
                self.model = text(event, "model");
                self.tool_count = event
                    .get("tools")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
            }
            Some("assistant") => {
                self.push_turn(event);
                let turn = self.turn_usage.len().saturating_sub(1);
                for block in content(event) {
                    match block.get("type").and_then(Value::as_str) {
                        Some("thinking" | "redacted_thinking") => {
                            if let Some(last) = self.turn_usage.last_mut() {
                                last.thinking = true;
                            }
                        }
                        Some("text") => {
                            let bytes = text(block, "text").map_or(0, |t| t.len());
                            if let Some(last) = self.turn_usage.last_mut() {
                                last.text_bytes += bytes;
                            }
                        }
                        Some("tool_use") => started.push(self.push_call(block, turn)),
                        _ => {}
                    }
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
                    let images = result_images(block.get("content"));
                    let failed = block.get("is_error").and_then(Value::as_bool) == Some(true);
                    self.unread.0 += body.len();
                    self.unread.1 += images;
                    if let Some(call) = self.calls.get_mut(index) {
                        call.result_bytes = body.len();
                        call.error = failed.then(|| error_kind(&body));
                        call.images = images;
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
                    self.usage = Usage::from_json(usage);
                    self.tokens_in = self.usage.input();
                    self.tokens_out = self.usage.output;
                }
                self.side_tokens = self.side_tokens(event);
                self.thinking = self.thinking(event);
                if self.usage_limit.is_some() {
                    self.stop = Some(limit::STOP.to_owned());
                }
            }
            _ => {}
        }
        started
    }

    /// Records a `tool_use` block made in `turn`. Returns the tool's short name.
    fn push_call(&mut self, block: &Value, turn: usize) -> String {
        let name = short_name(&text(block, "name").unwrap_or_default());
        if let Some(id) = text(block, "id") {
            self.pending.insert(id, self.calls.len());
        }
        let input = block.get("input").cloned().unwrap_or(Value::Null);
        let input_bytes = input.to_string().len();
        if let Some(last) = self.turn_usage.last_mut() {
            last.tool_input_bytes += input_bytes;
        }
        self.calls.push(ToolCall {
            name: name.clone(),
            turn,
            input_bytes,
            code_bytes: input
                .get("code")
                .and_then(Value::as_str)
                .map_or(0, str::len),
            ..ToolCall::default()
        });
        name
    }

    /// The main model's thinking tokens: its `modelUsage` entry, else the result's
    /// `output_tokens_details`.
    fn thinking(&self, event: &Value) -> Option<u64> {
        let model = self.model.as_deref().and_then(|m| {
            event
                .get("modelUsage")?
                .get(m)?
                .get("thinkingTokens")?
                .as_u64()
        });
        model.or_else(|| {
            event
                .pointer("/usage/output_tokens_details/thinking_tokens")
                .and_then(Value::as_u64)
        })
    }

    /// Records the usage of the call an assistant message came from. One call can
    /// come as several messages with the same ID, one per content block, each with the
    /// call's usage. They count once.
    fn push_turn(&mut self, event: &Value) {
        let Some(usage) = event.pointer("/message/usage") else {
            return;
        };
        let usage = Usage::from_json(usage);
        let id = event
            .pointer("/message/id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(last) = self.turn_usage.last_mut()
            && id.is_some()
            && last.id == id
        {
            last.usage = usage;
            return;
        }
        let (result_bytes, images) = std::mem::take(&mut self.unread);
        self.turn_usage.push(Turn {
            usage,
            result_bytes,
            images,
            id,
            ..Turn::default()
        });
    }

    /// Tokens of every model in the result's `modelUsage` but the main one.
    fn side_tokens(&self, event: &Value) -> u64 {
        let Some(models) = event.get("modelUsage").and_then(Value::as_object) else {
            return 0;
        };
        models
            .iter()
            .filter(|(id, _)| Some(id.as_str()) != self.model.as_deref())
            .flat_map(|(_, u)| {
                [
                    "inputTokens",
                    "outputTokens",
                    "cacheReadInputTokens",
                    "cacheCreationInputTokens",
                ]
                .map(|key| number(u, key))
            })
            .sum()
    }

    /// Images among every tool result, such as screenshots.
    pub fn screenshots(&self) -> u32 {
        self.calls.iter().map(|c| c.images).sum()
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

/// How many image blocks a tool result holds.
fn result_images(content: Option<&Value>) -> u32 {
    match content {
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("image"))
            .count() as u32,
        _ => 0,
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

    /// A real run: Playwright MCP opens a page, snapshots it and takes a screenshot,
    /// on Opus 5.5. Long text and the image data are cut short.
    const PLAYWRIGHT_SCREENSHOT: &str = include_str!("testdata/playwright-screenshot.jsonl");

    #[test]
    fn reads_per_turn_usage_from_a_recorded_stream() {
        let mut t = Transcript::default();
        for line in PLAYWRIGHT_SCREENSHOT.lines() {
            t.push_line(line);
        }
        assert!(t.finished());
        assert_eq!(t.tool_count, 25);
        assert_eq!(t.calls.len(), 3);
        assert_eq!(t.screenshots(), 1);
        assert_eq!(t.calls[2].images, 1);
        let inputs: Vec<u64> = t.turn_usage.iter().map(|u| u.usage.input()).collect();
        assert_eq!(inputs, [8427, 8628, 8769, 10203]);
        assert_eq!(t.turn_usage[0].usage.cache_write, 8425);
        assert_eq!(t.turn_usage[3].images, 1);
        assert_eq!(t.turn_usage[0].images, 0);
        // The per-turn input adds up to the result's, which is exact.
        let summed: u64 = t.turn_usage.iter().map(|u| u.usage.input()).sum();
        assert_eq!(summed, t.usage.input());
        assert_eq!(
            (t.usage.fresh, t.usage.cache_read, t.usage.cache_write),
            (8, 25_818, 10_201)
        );
        assert_eq!(t.usage.cache_write_1h, 10_201);
        assert_eq!(t.usage.output, 182);
        // A small model ran alongside, outside the main model's usage.
        assert_eq!(t.side_tokens, 1214 + 22);
    }

    #[test]
    fn one_call_split_over_several_messages_counts_once() {
        let usage = json!({"input_tokens": 3, "cache_read_input_tokens": 100, "output_tokens": 9});
        let mut t = Transcript::default();
        for block in [
            json!({"type": "text", "text": "hm"}),
            json!({"type": "tool_use", "id": "a", "name": "x"}),
        ] {
            t.push(&json!({"type": "assistant", "message": {"id": "m1", "content": [block], "usage": usage}}));
        }
        t.push(&tool_result(
            "a",
            json!([{"type": "text", "text": "ok"}, {"type": "image", "source": {}}]),
            false,
        ));
        t.push(
            &json!({"type": "assistant", "message": {"id": "m2", "content": [], "usage": usage}}),
        );
        assert_eq!(t.turn_usage.len(), 2);
        assert_eq!(t.turn_usage[1].images, 1);
        assert_eq!(t.turn_usage[1].result_bytes, 2);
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
