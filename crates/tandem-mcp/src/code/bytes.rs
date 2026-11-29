//! Which API calls inside one code mode run produced the bytes of its answer.
//!
//! Measurement only. A run records what each `tandem` call returned to the script.
//! When it ends, each string in the answer is traced to the latest call that returned
//! it, whole or line by line, and the bytes are logged as one `tracing` event. The
//! agent's answer is never changed. The benchmark reads the event from the app's log.
//!
//! Bytes are counted as they appear in the answer's JSON text, escapes included. Keys,
//! numbers, punctuation and strings the script made itself count as `other`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

/// Strings shorter than this are not traced: they match by chance.
const MIN_MATCH: usize = 12;

/// Most string bytes kept per call. A run that returns more than this from one call is
/// traced against its first part only.
const MAX_KEPT: usize = 512 * 1024;

/// What one run's calls returned, kept for tracing the answer.
#[derive(Debug, Default)]
pub(crate) struct CallBytes {
    calls: Vec<Returned>,
}

#[derive(Debug)]
struct Returned {
    op: String,
    /// Bytes of the value as JSON, as the script received it.
    bytes: usize,
    /// Its strings of at least [`MIN_MATCH`] bytes.
    strings: Vec<String>,
}

impl CallBytes {
    /// Records what a call returned to the script, or the error it threw.
    pub(crate) fn record(&mut self, op: &str, answer: &Result<Value, String>) {
        let mut strings = Vec::new();
        let bytes = match answer {
            Ok(value) => {
                let mut kept = 0;
                collect(value, &mut strings, &mut kept);
                value.to_string().len()
            }
            Err(message) => {
                strings.push(message.clone());
                message.len()
            }
        };
        self.calls.push(Returned {
            op: op.to_owned(),
            bytes,
            strings,
        });
    }

    /// Traces the answer's text, the tool result's JSON, to the calls. Returns the
    /// stats as JSON, for the log.
    pub(crate) fn attribute(&self, answer: &str) -> Value {
        let mut ops: BTreeMap<&str, (u32, usize, usize)> = BTreeMap::new();
        for call in &self.calls {
            let entry = ops.entry(call.op.as_str()).or_default();
            entry.0 += 1;
            entry.1 += call.bytes;
        }
        let value = serde_json::from_str::<Value>(answer).unwrap_or(Value::Null);
        let mut strings = Vec::new();
        leaves(&value, &mut strings);
        for s in strings {
            for (op, bytes) in self.trace(s) {
                if let Some(entry) = ops.get_mut(op) {
                    entry.2 += bytes;
                }
            }
        }
        let traced: usize = ops.values().map(|e| e.2).sum();
        let ops: serde_json::Map<String, Value> = ops
            .into_iter()
            .map(|(op, (calls, returned, answer))| {
                (
                    op.to_owned(),
                    json!({ "calls": calls, "returned_bytes": returned, "answer_bytes": answer }),
                )
            })
            .collect();
        json!({
            "answer_bytes": answer.len(),
            "other_bytes": answer.len().saturating_sub(traced),
            "ops": ops,
        })
    }

    /// The bytes of one answer string each op produced: the whole string from the latest
    /// call that holds it, else line by line.
    fn trace<'a>(&'a self, s: &str) -> Vec<(&'a str, usize)> {
        if s.len() < MIN_MATCH {
            return Vec::new();
        }
        if let Some(op) = self.source(s) {
            return vec![(op, escaped(s) + 2)];
        }
        s.split('\n')
            .filter(|line| line.trim().len() >= MIN_MATCH)
            .filter_map(|line| Some((self.source(line)?, escaped(line) + 2)))
            .collect()
    }

    /// The op of the latest call that returned a string holding `s`.
    fn source(&self, s: &str) -> Option<&str> {
        self.calls
            .iter()
            .rev()
            .find(|c| c.strings.iter().any(|held| held.contains(s)))
            .map(|c| c.op.as_str())
    }
}

/// Logs a run's stats as the `code mode bytes` event.
pub(crate) fn log(tool: &str, agent: impl std::fmt::Display, code_bytes: usize, stats: &Value) {
    // `stats` goes last, so a reader takes the rest of the line as its JSON.
    tracing::info!(%agent, tool, code_bytes, stats = %stats, "code mode bytes");
}

/// The strings of at least [`MIN_MATCH`] bytes in `value`, up to [`MAX_KEPT`] bytes.
fn collect(value: &Value, out: &mut Vec<String>, kept: &mut usize) {
    match value {
        Value::String(s) if s.len() >= MIN_MATCH && *kept + s.len() <= MAX_KEPT => {
            *kept += s.len();
            out.push(s.clone());
        }
        Value::Array(items) => items.iter().for_each(|v| collect(v, out, kept)),
        Value::Object(map) => map.values().for_each(|v| collect(v, out, kept)),
        _ => {}
    }
}

/// Every string value in `value`, keys left out.
fn leaves<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    match value {
        Value::String(s) => out.push(s),
        Value::Array(items) => items.iter().for_each(|v| leaves(v, out)),
        Value::Object(map) => map.values().for_each(|v| leaves(v, out)),
        _ => {}
    }
}

/// The bytes of `s` as a JSON string, without its quotes.
fn escaped(s: &str) -> usize {
    Value::String(s.to_owned()).to_string().len() - 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "- heading \"Orders\" [ref=e1]\n- row \"Order 4137 | Pending\" [ref=e2]\n- row \"Order 4138 | Shipped\" [ref=e3]";

    fn stats(calls: &[(&str, Value)], answer: Value) -> Value {
        let mut bytes = CallBytes::default();
        for (op, value) in calls {
            bytes.record(op, &Ok(value.clone()));
        }
        bytes.attribute(&answer.to_string())
    }

    #[test]
    fn a_returned_snapshot_counts_as_the_snapshot() {
        let s = stats(
            &[
                ("openTab", json!("tab-1")),
                ("snapshot", json!({ "text": PAGE })),
            ],
            json!({ "result": PAGE }),
        );
        let answer = json!({ "result": PAGE }).to_string().len();
        assert_eq!(s["answer_bytes"], answer);
        let snap = s["ops"]["snapshot"]["answer_bytes"].as_u64().unwrap_or(0) as usize;
        assert_eq!(snap, escaped(PAGE) + 2);
        // Only the key and braces are left.
        assert_eq!(s["other_bytes"], answer - snap);
        assert_eq!(s["ops"]["openTab"]["answer_bytes"], 0);
        assert_eq!(s["ops"]["openTab"]["calls"], 1);
    }

    #[test]
    fn filtered_lines_trace_to_their_call_and_new_text_to_other() {
        let lines = "- row \"Order 4137 | Pending\" [ref=e2]\nfound 1 pending order here";
        let s = stats(
            &[("snapshot", json!({ "text": PAGE }))],
            json!({ "result": lines }),
        );
        let traced = s["ops"]["snapshot"]["answer_bytes"].as_u64().unwrap_or(0) as usize;
        assert_eq!(
            traced,
            escaped("- row \"Order 4137 | Pending\" [ref=e2]") + 2
        );
        assert!(s["other_bytes"].as_u64().unwrap_or(0) > 26);
    }

    #[test]
    fn the_latest_call_wins_and_errors_trace() {
        let mut bytes = CallBytes::default();
        bytes.record("snapshot", &Ok(json!({ "text": PAGE })));
        bytes.record("click", &Ok(json!({ "snapshot": { "text": PAGE } })));
        bytes.record("click", &Err("click: stale ref e9".to_owned()));
        let s =
            bytes.attribute(&json!({ "result": PAGE, "error": "click: stale ref e9" }).to_string());
        assert_eq!(s["ops"]["snapshot"]["answer_bytes"], 0);
        assert_eq!(s["ops"]["click"]["calls"], 2);
        let click = s["ops"]["click"]["answer_bytes"].as_u64().unwrap_or(0) as usize;
        assert_eq!(click, escaped(PAGE) + 2 + "click: stale ref e9".len() + 2);
    }

    #[test]
    fn short_strings_and_bad_json_count_as_other() {
        let s = stats(
            &[("snapshot", json!({ "text": "ok" }))],
            json!({ "result": "ok" }),
        );
        assert_eq!(s["ops"]["snapshot"]["answer_bytes"], 0);
        let bytes = CallBytes::default();
        assert_eq!(bytes.attribute("not json")["other_bytes"], 8);
    }
}
