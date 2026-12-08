//! The `Tandem.*` password messages CEF patch 0008 answers, built and read here.
//! Pure, so its tests run without CEF.
//!
//! No message from CEF carries a password. Only [`add_logins`] sends them, into a
//! buffer wiped on drop.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{ImportedLogin, SaveAnswer, SaveOffer};

/// Turns the password manager on or off in a tab.
const SET: &str = "Tandem.setPasswords";
/// Answers a save offer.
const ANSWER: &str = "Tandem.answerPasswordSave";
/// Adds imported logins to the profile's store.
const ADD: &str = "Tandem.addLogins";
/// The event CEF sends when the password manager wants to offer a save.
const OFFERED: &str = "Tandem.passwordSaveOffered";

/// Messages from CEF longer than this are never ours. A frame capture's reply on
/// the same observer runs to megabytes, so it is skipped before parsing.
pub(super) const MAX_MESSAGE: usize = 2048;

fn call(id: i32, method: &str, params: Value) -> Vec<u8> {
    json!({ "id": id, "method": method, "params": params })
        .to_string()
        .into_bytes()
}

/// Turns the password manager on or off.
pub(super) fn set(id: i32, enabled: bool) -> Vec<u8> {
    call(id, SET, json!({ "enabled": enabled }))
}

/// The human's answer to offer `offer`.
pub(super) fn answer(id: i32, offer: i32, answer: SaveAnswer) -> Vec<u8> {
    let answer = match answer {
        SaveAnswer::Save => "save",
        SaveAnswer::Never => "never",
        SaveAnswer::NotNow => "notNow",
    };
    call(id, ANSWER, json!({ "offer": offer, "answer": answer }))
}

/// Adds `logins` to the store. Written straight into a wiped buffer, never through a
/// `serde_json::Value`, which would leave copies of each password behind.
pub(super) fn add_logins(id: i32, logins: &[ImportedLogin]) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(64 + logins.len() * 128));
    let quote = |out: &mut Vec<u8>, text: &str| {
        // serde_json escapes a &str without building an owned copy of it.
        let _ = serde_json::to_writer(&mut *out, text);
    };
    out.extend_from_slice(
        format!(r#"{{"id":{id},"method":"{ADD}","params":{{"logins":["#).as_bytes(),
    );
    for (i, login) in logins.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        out.extend_from_slice(br#"{"url":"#);
        quote(&mut out, &login.url);
        out.extend_from_slice(br#","signonRealm":"#);
        quote(&mut out, &login.signon_realm);
        out.extend_from_slice(br#","username":"#);
        quote(&mut out, &login.username);
        out.extend_from_slice(br#","password":"#);
        quote(&mut out, &login.password);
        out.push(b'}');
    }
    out.extend_from_slice(b"]}}");
    out
}

/// A message from CEF this module cares about.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Incoming {
    /// The password manager wants to offer a save.
    Offered(SaveOffer),
    /// The reply to a call: its result's `added`, or `None` for an error.
    Reply { id: i32, added: Option<usize> },
}

#[derive(Deserialize)]
struct Raw {
    id: Option<i32>,
    method: Option<String>,
    params: Option<OfferedParams>,
    result: Option<ReplyResult>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct OfferedParams {
    offer: i32,
    origin: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    update: bool,
}

#[derive(Deserialize)]
struct ReplyResult {
    added: Option<usize>,
}

/// Reads one message. `None` for anything else, including messages too long to be
/// ours.
pub(super) fn read(message: &[u8]) -> Option<Incoming> {
    if message.len() > MAX_MESSAGE {
        return None;
    }
    // Other events on the observer may carry params of other shapes.
    let raw: Raw = serde_json::from_slice(message).ok()?;
    match (raw.id, raw.method.as_deref()) {
        (None, Some(OFFERED)) => {
            let p = raw.params?;
            Some(Incoming::Offered(SaveOffer {
                offer: p.offer,
                origin: p.origin,
                username: p.username,
                update: p.update,
            }))
        }
        (Some(id), None) if raw.error.is_some() => Some(Incoming::Reply { id, added: None }),
        (Some(id), None) => Some(Incoming::Reply {
            id,
            added: raw.result.and_then(|r| r.added),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn builds_the_calls() {
        assert_eq!(
            parse(&set(3, true)),
            json!({ "id": 3, "method": "Tandem.setPasswords", "params": { "enabled": true } })
        );
        assert_eq!(
            parse(&answer(4, 9, SaveAnswer::NotNow))["params"],
            json!({ "offer": 9, "answer": "notNow" })
        );
    }

    #[test]
    fn add_logins_escapes_every_field() {
        let logins = [
            ImportedLogin {
                url: "https://a.test/login".into(),
                signon_realm: "https://a.test/".into(),
                username: "ann \"the\" admin".into(),
                password: Zeroizing::new("p\\w\"d\n".into()),
            },
            ImportedLogin {
                url: "https://b.test/".into(),
                signon_realm: "https://b.test/".into(),
                username: String::new(),
                password: Zeroizing::new("two".into()),
            },
        ];
        let message = parse(&add_logins(7, &logins));
        assert_eq!(message["id"], 7);
        assert_eq!(message["method"], "Tandem.addLogins");
        let sent = &message["params"]["logins"];
        assert_eq!(sent[0]["username"], "ann \"the\" admin");
        assert_eq!(sent[0]["password"], "p\\w\"d\n");
        assert_eq!(sent[0]["signonRealm"], "https://a.test/");
        assert_eq!(sent[1]["password"], "two");
    }

    #[test]
    fn reads_an_offer() {
        let event = br#"{"method":"Tandem.passwordSaveOffered","params":{"offer":2,"origin":"https://a.test","username":"ann","update":true}}"#;
        assert_eq!(
            read(event),
            Some(Incoming::Offered(SaveOffer {
                offer: 2,
                origin: "https://a.test".into(),
                username: "ann".into(),
                update: true,
            }))
        );
    }

    #[test]
    fn reads_replies_and_skips_the_rest() {
        assert_eq!(
            read(br#"{"id":5,"result":{"added":12}}"#),
            Some(Incoming::Reply {
                id: 5,
                added: Some(12)
            })
        );
        assert_eq!(
            read(br#"{"id":6,"error":{"code":-32000,"message":"password call failed"}}"#),
            Some(Incoming::Reply { id: 6, added: None })
        );
        assert_eq!(
            read(br#"{"method":"Page.loadEventFired","params":{"timestamp":1}}"#),
            None
        );
        assert_eq!(read(b"not json"), None);
        let huge = format!(
            r#"{{"id":1,"result":{{"data":"{}"}}}}"#,
            "A".repeat(MAX_MESSAGE)
        );
        assert_eq!(read(huge.as_bytes()), None);
    }
}
