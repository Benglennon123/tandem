//! The DevTools protocol's wire format: method calls out, replies and events in.
//!
//! Pure, so it is tested without CEF. `embed::devtools` sends and receives the bytes.
//! Protocol JSON never leaves this crate.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use serde_json::{Map, Value, json};

/// One message from the page's DevTools agent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Incoming {
    /// The answer to the call with this ID: its result, or the protocol's error text.
    Reply {
        /// The call's ID.
        id: i32,
        /// The result object, or the error message.
        result: Result<Value, String>,
    },
    /// Something happened in the page.
    Event(Event),
}

/// A DevTools event, such as `Page.loadEventFired`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Event {
    /// The event's name.
    pub(crate) method: String,
    /// Its parameters.
    pub(crate) params: Value,
    /// The attached target it came from, such as an out-of-process frame. `None` for
    /// the page itself.
    pub(crate) session: Option<String>,
}

/// Encodes a call. `session` sends it to an attached target instead of the page.
pub(crate) fn encode(id: i32, method: &str, params: Value, session: Option<&str>) -> Vec<u8> {
    let mut message = Map::new();
    message.insert("id".to_owned(), json!(id));
    message.insert("method".to_owned(), json!(method));
    if !params.is_null() {
        message.insert("params".to_owned(), params);
    }
    if let Some(session) = session {
        message.insert("sessionId".to_owned(), json!(session));
    }
    Value::Object(message).to_string().into_bytes()
}

/// The session a call goes to. Key, text and drag input go to the page, which routes
/// it to the frame with focus or under the pointer, as it does a person's. Mouse
/// events go where they are aimed, in that frame's viewport coordinates: routed by
/// the page, a press can land on the page and its release in the frame. Every other
/// call goes to the frame's own session.
pub(crate) fn session_for<'a>(method: &str, session: Option<&'a str>) -> Option<&'a str> {
    if method.starts_with("Input.") && method != "Input.dispatchMouseEvent" {
        None
    } else {
        session
    }
}

/// Reads one message. `None` if it is not JSON or not a reply or an event.
pub(crate) fn parse(bytes: &[u8]) -> Option<Incoming> {
    let mut message: Map<String, Value> = serde_json::from_slice(bytes).ok()?;
    if let Some(id) = message.get("id").and_then(Value::as_i64) {
        let id = i32::try_from(id).ok()?;
        let result = match message.remove("error") {
            Some(error) => Err(error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("devtools call failed")
                .to_owned()),
            None => Ok(message.remove("result").unwrap_or(Value::Null)),
        };
        return Some(Incoming::Reply { id, result });
    }
    let method = message.get("method")?.as_str()?.to_owned();
    Some(Incoming::Event(Event {
        method,
        params: message.remove("params").unwrap_or(Value::Null),
        session: message
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }))
}

/// Params for `Network.enable`. Agent pages read request events to tell when a page
/// settles, never response bodies, so DevTools keeps no copy of them.
pub(crate) fn network_enable() -> Value {
    json!({ "maxTotalBufferSize": 0, "maxResourceBufferSize": 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_carry_params_and_session_only_when_given() {
        let call = encode(7, "DOM.enable", Value::Null, None);
        assert_eq!(call, br#"{"id":7,"method":"DOM.enable"}"#);
        let call = encode(8, "DOM.focus", json!({ "backendNodeId": 3 }), Some("s1"));
        let back: Value = serde_json::from_slice(&call).unwrap();
        assert_eq!(
            back,
            json!({ "id": 8, "method": "DOM.focus", "params": { "backendNodeId": 3 }, "sessionId": "s1" })
        );
    }

    #[test]
    fn input_goes_to_the_page_and_the_rest_to_the_frame() {
        assert_eq!(
            session_for("Input.dispatchMouseEvent", Some("s1")),
            Some("s1")
        );
        assert_eq!(session_for("Input.dispatchDragEvent", Some("s1")), None);
        assert_eq!(session_for("Input.insertText", Some("s1")), None);
        assert_eq!(session_for("DOM.focus", Some("s1")), Some("s1"));
        assert_eq!(session_for("DOM.focus", None), None);
    }

    #[test]
    fn replies_and_errors_and_events_are_told_apart() {
        assert_eq!(
            parse(br#"{"id":3,"result":{"nodes":[]}}"#),
            Some(Incoming::Reply {
                id: 3,
                result: Ok(json!({ "nodes": [] }))
            })
        );
        assert_eq!(
            parse(br#"{"id":4,"error":{"code":-32000,"message":"No node with given id"}}"#),
            Some(Incoming::Reply {
                id: 4,
                result: Err("No node with given id".to_owned())
            })
        );
        assert_eq!(
            parse(br#"{"method":"Page.loadEventFired","params":{"timestamp":1},"sessionId":"f1"}"#),
            Some(Incoming::Event(Event {
                method: "Page.loadEventFired".to_owned(),
                params: json!({ "timestamp": 1 }),
                session: Some("f1".to_owned()),
            }))
        );
        assert_eq!(parse(b"not json"), None);
        assert_eq!(parse(br#"{"hello":1}"#), None);
    }

    #[test]
    fn network_keeps_no_response_bodies() {
        assert_eq!(
            network_enable(),
            json!({ "maxTotalBufferSize": 0, "maxResourceBufferSize": 0 })
        );
    }
}
