//! Claude Code's `stream-json` lines, in and out. One JSON object per line. Only
//! what the panel shows is read: the session, the agent's words, which tool it
//! used, and how each turn ended. Everything else is skipped.

use serde_json::{Value, json};

/// Something the agent said or did, in the order it happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The CLI started a session with this id.
    Started {
        /// Its session id, to resume it.
        session: String,
    },
    /// The agent said something to the human.
    Text(String),
    /// The agent called a tool, such as `mcp__tandem__execute`.
    Tool(String),
    /// A turn ended, and the agent waits for the human.
    Done {
        /// What the turn cost on the human's plan, in US dollars, when known.
        cost_usd: Option<f64>,
        /// Why it failed, when it did.
        error: Option<String>,
    },
}

/// Reads one line the CLI wrote. Lines it does not know, and blank or broken
/// ones, give nothing.
#[must_use]
pub fn parse_line(line: &str) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
        return Vec::new();
    };
    match v["type"].as_str() {
        Some("system") if v["subtype"] == "init" => v["session_id"]
            .as_str()
            .map(|s| Event::Started {
                session: s.to_owned(),
            })
            .into_iter()
            .collect(),
        Some("assistant") => v["message"]["content"]
            .as_array()
            .map(|blocks| blocks.iter().filter_map(block).collect())
            .unwrap_or_default(),
        Some("result") => {
            let failed = v["is_error"].as_bool().unwrap_or(false)
                || v["subtype"].as_str().is_some_and(|s| s != "success");
            let error = failed.then(|| {
                v["result"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| v["subtype"].as_str())
                    .unwrap_or("the agent stopped")
                    .to_owned()
            });
            vec![Event::Done {
                cost_usd: v["total_cost_usd"].as_f64(),
                error,
            }]
        }
        _ => Vec::new(),
    }
}

fn block(b: &Value) -> Option<Event> {
    match b["type"].as_str()? {
        "text" => {
            let text = b["text"].as_str()?.trim();
            (!text.is_empty()).then(|| Event::Text(text.to_owned()))
        }
        "tool_use" => Some(Event::Tool(b["name"].as_str()?.to_owned())),
        _ => None,
    }
}

/// The line that sends the human's message.
#[must_use]
pub fn user_line(text: &str) -> String {
    json!({
        "type": "user",
        "message": { "role": "user", "content": [{ "type": "text", "text": text }] },
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_gives_the_session() {
        let line = r#"{"type":"system","subtype":"init","session_id":"abc","tools":[]}"#;
        assert_eq!(
            parse_line(line),
            [Event::Started {
                session: "abc".into()
            }]
        );
    }

    #[test]
    fn assistant_text_and_tools_come_in_order() {
        let line = r#"{"type":"assistant","message":{"content":[
            {"type":"thinking","thinking":""},
            {"type":"text","text":"  Looking now. "},
            {"type":"tool_use","name":"mcp__tandem__execute","input":{}},
            {"type":"text","text":"   "}]}}"#
            .replace('\n', "");
        assert_eq!(
            parse_line(&line),
            [
                Event::Text("Looking now.".into()),
                Event::Tool("mcp__tandem__execute".into())
            ]
        );
    }

    #[test]
    fn a_good_result_has_its_cost() {
        let line = r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.016}"#;
        assert_eq!(
            parse_line(line),
            [Event::Done {
                cost_usd: Some(0.016),
                error: None
            }]
        );
    }

    #[test]
    fn a_failed_result_says_why() {
        let line = r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#;
        assert_eq!(
            parse_line(line),
            [Event::Done {
                cost_usd: None,
                error: Some("error_max_turns".into())
            }]
        );
        let line =
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#;
        assert!(matches!(
            &parse_line(line)[..],
            [Event::Done { error: Some(e), .. }] if e == "Not logged in"
        ));
    }

    #[test]
    fn other_lines_give_nothing() {
        for line in [
            "",
            "not json",
            r#"{"type":"rate_limit_event"}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result"}]}}"#,
        ] {
            assert!(parse_line(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn a_user_line_round_trips() {
        let v: Value = serde_json::from_str(&user_line("say \"hi\"\nthen stop")).unwrap();
        assert_eq!(v["type"], "user");
        assert_eq!(v["message"]["content"][0]["text"], "say \"hi\"\nthen stop");
    }
}
