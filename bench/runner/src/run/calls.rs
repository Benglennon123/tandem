//! Where a run's money went, call by call.
//!
//! Each tool call costs twice. Its input, a script in code mode, is output the model
//! wrote. Its result is new context: written to the cache once, then read on every
//! later turn. Both are priced here with the run's own [`Rates`].
//!
//! A result's tokens come from the next turn's input growth, less what the turn before
//! wrote (see [`usage::added`]). Results that arrived together split that growth by
//! bytes. A result no later turn read is estimated from bytes, at the run's measured
//! tokens per byte, else [`BYTES_PER_TOKEN`].
//!
//! For code mode, the app logs which API calls inside each run produced the bytes of
//! its answer (`tandem_mcp::code::bytes`). [`logged`] reads those events and [`of`]
//! joins them to the calls.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::cost::Rates;
use super::transcript::Transcript;
use super::usage::{self, OutputSplit};

/// Bytes per token for a result with nothing measured on its run. Rough: tool results
/// are mostly JSON with escapes, which tokenize worse than prose.
pub const BYTES_PER_TOKEN: f64 = 2.5;

/// What an image counts as, in bytes, when results that arrived together split their
/// growth. About 1,500 tokens.
const IMAGE_BYTES: usize = 4_000;

/// Where a call's result tokens come from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokensFrom {
    /// The next turn's input growth, from the API's usage.
    Usage,
    /// The result's bytes over a tokens per byte figure.
    #[default]
    Estimate,
}

/// One tool call, what it returned and what it cost.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallCost {
    /// The tool's short name.
    pub name: String,
    /// The model call that made it, from 0.
    pub turn: usize,
    /// Bytes of text it returned to the model.
    pub result_bytes: usize,
    /// Tokens of what it returned.
    pub result_tokens: u64,
    /// Where `result_tokens` comes from.
    pub tokens_from: TokensFrom,
    /// Images it returned.
    pub images: u32,
    /// The error's kind, if it failed.
    pub error: Option<String>,
    /// Bytes of its input as JSON.
    pub input_bytes: usize,
    /// Tokens of its input, at the run's output tokens per byte. An estimate.
    pub input_tokens: u64,
    /// What its result cost: one cache write, then a read per later turn.
    pub result_usd: f64,
    /// What its input cost: output, then a cache write and a read per later turn.
    pub input_usd: f64,
    /// For code mode: the bytes of the result each API call produced, with `other` for
    /// what the script made itself. Empty when the app did not log it.
    pub ops: Vec<OpBytes>,
}

/// The bytes one kind of API call produced inside a code mode run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpBytes {
    /// The API call, such as `snapshot`, or `other`.
    pub op: String,
    /// How many times the script called it.
    pub calls: u32,
    /// Bytes it returned to the script, as JSON.
    pub returned_bytes: usize,
    /// Bytes of the result sent to the model that came from it.
    pub result_bytes: usize,
}

/// One `code mode bytes` event from the app's log.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Logged {
    /// `execute` or `run_recipe`.
    pub tool: String,
    /// Bytes of the script, 0 for a recipe.
    pub code_bytes: usize,
    /// The ops, `other` last.
    pub ops: Vec<OpBytes>,
}

/// Reads the `code mode bytes` events from an app log.
pub fn logged(log: &str) -> Vec<Logged> {
    log.lines().filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Logged> {
    if !line.contains("code mode bytes") {
        return None;
    }
    let field = |key: &str| {
        let at = line.find(&format!(" {key}="))? + key.len() + 2;
        // A `&str` field is logged quoted, a number bare.
        line[at..].split(' ').next().map(|v| v.trim_matches('"'))
    };
    let stats: Value = serde_json::from_str(&line[line.find(" stats=")? + 7..]).ok()?;
    let n = |v: &Value, key: &str| v.get(key).and_then(Value::as_u64).unwrap_or(0);
    let mut ops: Vec<OpBytes> = stats
        .get("ops")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(op, v)| OpBytes {
            op: op.clone(),
            calls: n(v, "calls") as u32,
            returned_bytes: n(v, "returned_bytes") as usize,
            result_bytes: n(v, "answer_bytes") as usize,
        })
        .collect();
    ops.push(OpBytes {
        op: "other".to_owned(),
        result_bytes: n(&stats, "other_bytes") as usize,
        ..OpBytes::default()
    });
    Some(Logged {
        tool: field("tool")?.to_owned(),
        code_bytes: field("code_bytes")?.parse().ok()?,
        ops,
    })
}

/// Every call of the transcript with its tokens and cost. `logged` are the app's code
/// mode events, in order.
pub fn of(t: &Transcript, out: &OutputSplit, rates: &Rates, logged: &[Logged]) -> Vec<CallCost> {
    let turns = &t.turn_usage;
    let added = usage::added(turns, out);
    let weight = |c: &super::transcript::ToolCall| c.result_bytes + c.images as usize * IMAGE_BYTES;
    let mut calls: Vec<CallCost> = t
        .calls
        .iter()
        .map(|c| CallCost {
            name: c.name.clone(),
            turn: c.turn,
            result_bytes: c.result_bytes,
            images: c.images,
            error: c.error.clone(),
            input_bytes: c.input_bytes,
            input_tokens: (c.input_bytes as f64 * out.tokens_per_byte).round() as u64,
            ..CallCost::default()
        })
        .collect();
    // Split each turn's growth over the results that arrived with it.
    for (turn, grew) in added.iter().enumerate() {
        let mine: Vec<usize> = (0..calls.len())
            .filter(|&i| t.calls[i].turn == turn)
            .collect();
        let total: usize = mine.iter().map(|&i| weight(&t.calls[i])).sum();
        for &i in &mine {
            let share = if total == 0 {
                1.0 / mine.len() as f64
            } else {
                weight(&t.calls[i]) as f64 / total as f64
            };
            calls[i].result_tokens = (*grew as f64 * share).round() as u64;
            calls[i].tokens_from = TokensFrom::Usage;
        }
    }
    let (tokens, bytes) = calls
        .iter()
        .filter(|c| c.tokens_from == TokensFrom::Usage && c.images == 0)
        .fold((0, 0), |(t, b), c| {
            (t + c.result_tokens, b + c.result_bytes)
        });
    let per_byte = if bytes == 0 {
        1.0 / BYTES_PER_TOKEN
    } else {
        tokens as f64 / bytes as f64
    };
    for c in &mut calls {
        if c.tokens_from == TokensFrom::Estimate {
            c.result_tokens = (c.result_bytes as f64 * per_byte).round() as u64;
        }
        let sent = c.turn + 1;
        c.result_usd = rates.context(c.result_tokens, sent, turns.len());
        c.input_usd =
            c.input_tokens as f64 * rates.output + rates.context(c.input_tokens, sent, turns.len());
    }
    join(&mut calls, t, logged);
    calls
}

/// Gives each code mode call its logged ops. Events and calls go in the same order. An
/// event whose script size does not match the call's is skipped.
fn join(calls: &mut [CallCost], t: &Transcript, logged: &[Logged]) {
    let mut next = 0;
    for (call, raw) in calls.iter_mut().zip(&t.calls) {
        if !matches!(raw.name.as_str(), "execute" | "run_recipe") {
            continue;
        }
        let found = logged[next.min(logged.len())..].iter().position(|e| {
            e.tool == raw.name && (e.code_bytes == 0 || e.code_bytes == raw.code_bytes)
        });
        if let Some(at) = found {
            call.ops = logged[next + at].ops.clone();
            next += at + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::cost::CostSplit;

    const CHORE_BULK: &str = include_str!("testdata/tandem-chore-bulk.jsonl");
    const CHORE_BULK_LOG: &str = include_str!("testdata/tandem-chore-bulk.log");

    fn transcript() -> Transcript {
        let mut t = Transcript::default();
        for line in CHORE_BULK.lines() {
            t.push_line(line);
        }
        t
    }

    #[test]
    fn reads_the_apps_code_mode_events() {
        let line = r#"2026-11-29T17:38:53.534797Z  INFO serve_inner: tandem_mcp::code::bytes: code mode bytes agent=3314 tool="execute" code_bytes=120 stats={"answer_bytes":90,"other_bytes":20,"ops":{"snapshot":{"answer_bytes":70,"calls":1,"returned_bytes":900}}}"#;
        let got = logged(&format!("noise\n{line}\n"));
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].tool.as_str(), got[0].code_bytes), ("execute", 120));
        assert_eq!(got[0].ops[0].op, "snapshot");
        assert_eq!(
            (got[0].ops[0].result_bytes, got[0].ops[0].returned_bytes),
            (70, 900)
        );
        assert_eq!(got[0].ops[1].op, "other");
        assert_eq!(got[0].ops[1].result_bytes, 20);
    }

    #[test]
    fn prices_each_call_of_a_recorded_code_mode_run() {
        let t = transcript();
        let out = OutputSplit::of(&t.turn_usage, t.usage.output, t.thinking);
        let split = CostSplit::of(&t.usage, "claude-opus-5-5").unwrap_or_default();
        let rates = Rates::of(&t.usage, &split);
        let calls = of(&t, &out, &rates, &logged(CHORE_BULK_LOG));
        assert_eq!(calls.len(), t.calls.len());
        assert!(
            calls
                .iter()
                .all(|c| matches!(c.name.as_str(), "execute" | "screenshot"))
        );
        // Every call had a later turn, so its tokens are measured.
        assert!(calls.iter().all(|c| c.tokens_from == TokensFrom::Usage));
        // The first call returned a whole snapshot, 8 KB.
        assert_eq!(calls[0].result_bytes, 8277);
        assert!(calls[0].result_tokens > 2000);
        let added: u64 = usage::added(&t.turn_usage, &out).iter().sum();
        let summed: u64 = calls.iter().map(|c| c.result_tokens).sum();
        assert!(summed.abs_diff(added) <= calls.len() as u64);
        // The calls' cost is part of the run's, never more.
        let attributed: f64 = calls.iter().map(|c| c.result_usd + c.input_usd).sum();
        assert!(attributed > 0.0 && attributed < split.total());
        // Each call is joined to its logged ops, which add up to its result.
        for c in calls.iter().filter(|c| c.name == "execute") {
            assert!(!c.ops.is_empty(), "call in turn {} has no ops", c.turn);
            let bytes: usize = c.ops.iter().map(|o| o.result_bytes).sum();
            assert_eq!(bytes, c.result_bytes, "call in turn {}", c.turn);
        }
        let snapshot = calls[0].ops.iter().find(|o| o.op == "snapshot");
        assert!(snapshot.is_some_and(|o| o.result_bytes > 8000));
    }

    #[test]
    fn an_unread_result_is_estimated_and_costs_nothing() {
        let mut t = transcript();
        // Drop the final answer turn: the last call's result was never read.
        t.turn_usage.pop();
        let out = OutputSplit::of(&t.turn_usage, t.usage.output, t.thinking);
        let rates = Rates {
            cache_write: 1.0,
            cache_read: 0.1,
            output: 5.0,
        };
        let calls = of(&t, &out, &rates, &[]);
        let last = calls.last().cloned().unwrap_or_default();
        assert_eq!(last.tokens_from, TokensFrom::Estimate);
        assert!(last.result_tokens > 0);
        assert_eq!(last.result_usd, 0.0);
        assert!(calls.iter().all(|c| c.ops.is_empty()));
    }
}
