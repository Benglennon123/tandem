//! Telling a usage limit apart from a failed run.
//!
//! When the human's subscription runs out, Claude Code answers every prompt at once with
//! a message such as "You've hit your 5-hour limit". That run says nothing about the
//! harness. The runner stops the whole suite on it, keeps the runs done so far, and
//! exits non-zero, rather than scoring the rest as fails.

use serde_json::Value;

/// The stop reason a run gets when the driver hit a usage limit.
pub const STOP: &str = "usage_limit";

/// The driver's usage limit message, if this event is one. It reads the API error
/// Claude Code reports on the synthetic reply and on the result, and falls back to the
/// message's wording.
pub fn message(event: &Value) -> Option<String> {
    let flagged = matches!(
        event.get("api_error").and_then(Value::as_str),
        Some("usage_limit_reached")
    ) || event.get("error").and_then(Value::as_str) == Some("rate_limit");
    let text = match event.get("type").and_then(Value::as_str) {
        Some("result") => event.get("result").and_then(Value::as_str),
        Some("assistant") => event
            .pointer("/message/content/0/text")
            .and_then(Value::as_str),
        _ => None,
    };
    let worded = text.is_some_and(reads_like_limit);
    (flagged || worded).then(|| text.unwrap_or("usage limit reached").trim().to_owned())
}

/// Whether a reply reads as Claude Code's usage limit message.
fn reads_like_limit(text: &str) -> bool {
    let text = text.trim().to_lowercase().replace('\u{2019}', "'");
    let opens = [
        "you've hit your",
        "you have hit your",
        "you've reached your",
    ]
    .iter()
    .any(|start| text.starts_with(start));
    opens && text.len() < 200 && text.contains("limit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::transcript::Transcript;

    #[test]
    fn a_kept_usage_limit_stream_reads_as_the_limit() {
        let stream = include_str!("testdata/usage-limit.jsonl");
        let mut t = Transcript::default();
        for line in stream.lines() {
            t.push_line(line);
        }
        let limit = t.usage_limit.as_deref().unwrap_or_default();
        assert!(limit.starts_with("You've hit your 5-hour limit"), "{limit}");
        assert_eq!(t.stop.as_deref(), Some(STOP));
    }

    #[test]
    fn a_normal_answer_is_not_a_limit() {
        let result = serde_json::json!({"type": "result", "subtype": "success",
            "result": "Done. I hit your Save button and the limit field shows 5."});
        assert_eq!(message(&result), None);
        let mentions = serde_json::json!({"type": "result", "subtype": "success",
            "result": "The rate limit is 20 per minute.\nanswer: 20"});
        assert_eq!(message(&mentions), None);
    }

    #[test]
    fn the_wording_alone_is_enough() {
        let result = serde_json::json!({"type": "result", "subtype": "success",
            "result": "You've hit your weekly limit · resets Mon 9am"});
        assert!(message(&result).is_some());
    }
}
