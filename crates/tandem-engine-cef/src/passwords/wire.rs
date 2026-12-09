//! The `Tandem.*` password messages CEF patch 0012 answers, built and read here.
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

/// Replies from CEF longer than this are never ours. A frame capture's reply on
/// the same observer runs to megabytes, so it is skipped before parsing.
pub(super) const MAX_MESSAGE: usize = 2048;

/// The longest save offer read. The page chose the username in it, at any length.
const MAX_OFFER: usize = 64 * 1024;

/// How a save offer starts. Chromium writes a message's keys in order, so `method`
/// comes before `params`, and nothing a page chose comes before either.
const OFFER_START: &[u8] = br#"{"method":"Tandem.passwordSaveOffered","#;
/// How a reply with a result starts, from the patch or from DevTools.
const RESULT_START: &[u8] = br#"{"id":"#;
/// How the patch's own error reply starts. Chromium writes a message's keys in
/// order, so `error` comes before `id`.
const ERROR_START: &[u8] = br#"{"error":"#;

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

/// The most bytes [`add_logins`] can write for `logins`. JSON turns one byte into at
/// most six, as `\u0000`.
fn add_logins_bound(logins: &[ImportedLogin]) -> usize {
    let text: usize = logins
        .iter()
        .map(|l| l.url.len() + l.username.len() + l.password.len())
        .sum();
    96 + logins.len() * 48 + text * 6
}

/// Adds `logins` to the store. Written straight into a wiped buffer, never through a
/// `serde_json::Value`, which would leave copies of each password behind. The buffer
/// is sized up front: one that grew would leave its old, unwiped bytes behind.
pub(super) fn add_logins(id: i32, logins: &[ImportedLogin]) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(add_logins_bound(logins)));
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
    /// The reply to a call: its result, or `None` for an error. A CEF without the
    /// patch answers every call with an error.
    Reply { id: i32, result: Option<Reply> },
}

/// The result of a call.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(super) struct Reply {
    /// [`set`]: the patch is there, and the password manager is now on or off.
    pub(super) passwords: Option<bool>,
    /// [`add_logins`]: how many logins the store took.
    pub(super) added: Option<usize>,
    /// [`add_logins`]: how many it already held and left as they were.
    #[serde(default)]
    pub(super) skipped: usize,
}

#[derive(Deserialize)]
struct Raw {
    id: Option<i32>,
    method: Option<String>,
    params: Option<OfferedParams>,
    result: Option<Reply>,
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

/// Whether `message` could be a reply to a call, told without parsing it. An agent's
/// DevTools replies pass the same observer, so the caller parses one only while it
/// waits for a reply of its own.
pub(super) fn is_reply(message: &[u8]) -> bool {
    message.len() <= MAX_MESSAGE
        && (message.starts_with(RESULT_START) || message.starts_with(ERROR_START))
}

/// Whether `message` could be a save offer, told without parsing it.
pub(super) fn is_offer(message: &[u8]) -> bool {
    message.len() <= MAX_OFFER && message.starts_with(OFFER_START)
}

/// Reads one message. `None` for anything else, including messages too long to be
/// ours.
pub(super) fn read(message: &[u8]) -> Option<Incoming> {
    if !is_offer(message) && message.len() > MAX_MESSAGE {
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
        (Some(id), None) if raw.error.is_some() => Some(Incoming::Reply { id, result: None }),
        (Some(id), None) => Some(Incoming::Reply {
            id,
            result: Some(raw.result.unwrap_or_default()),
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
                username: "ann \"the\" admin".into(),
                password: Zeroizing::new("p\\w\"d\n".into()),
            },
            ImportedLogin {
                url: "https://b.test/".into(),
                username: String::new(),
                password: Zeroizing::new("two".into()),
            },
        ];
        let bytes = add_logins(7, &logins);
        assert!(bytes.len() <= add_logins_bound(&logins));
        let message = parse(&bytes);
        assert_eq!(message["id"], 7);
        assert_eq!(message["method"], "Tandem.addLogins");
        let sent = &message["params"]["logins"];
        assert_eq!(sent[0]["username"], "ann \"the\" admin");
        assert_eq!(sent[0]["password"], "p\\w\"d\n");
        assert!(sent[0].get("signonRealm").is_none());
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
    fn the_buffer_never_grows() {
        // Every byte a control character, the most JSON can swell.
        let logins = [ImportedLogin {
            url: "\u{1}".repeat(40),
            username: "\u{2}".repeat(40),
            password: Zeroizing::new("\u{3}".repeat(40)),
        }];
        let bytes = add_logins(i32::MIN, &logins);
        assert!(bytes.len() <= add_logins_bound(&logins));
        assert_eq!(bytes.capacity(), add_logins_bound(&logins));
        assert!(add_logins(1, &[]).len() <= add_logins_bound(&[]));
    }

    #[test]
    fn reads_replies_and_skips_the_rest() {
        assert_eq!(
            read(br#"{"id":5,"result":{"added":12,"skipped":3}}"#),
            Some(Incoming::Reply {
                id: 5,
                result: Some(Reply {
                    passwords: None,
                    added: Some(12),
                    skipped: 3
                })
            })
        );
        assert_eq!(
            read(br#"{"id":4,"result":{"passwords":true}}"#),
            Some(Incoming::Reply {
                id: 4,
                result: Some(Reply {
                    passwords: Some(true),
                    added: None,
                    skipped: 0
                })
            })
        );
        // What a CEF without the patch answers.
        assert_eq!(
            read(br#"{"id":6,"error":{"code":-32601,"message":"'Tandem.setPasswords' wasn't found"}}"#),
            Some(Incoming::Reply {
                id: 6,
                result: None
            })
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

    #[test]
    fn a_long_username_still_offers() {
        let offer = |username: &str| {
            format!(
                r#"{{"method":"Tandem.passwordSaveOffered","params":{{"offer":1,"origin":"https://example.com","update":false,"username":"{username}"}}}}"#
            )
        };
        let long = offer(&"\u{5b57}".repeat(1000));
        assert!(long.len() > MAX_MESSAGE);
        assert!(matches!(read(long.as_bytes()), Some(Incoming::Offered(_))));
        let endless = offer(&"x".repeat(MAX_OFFER));
        assert_eq!(read(endless.as_bytes()), None);
        // Another event that only mentions the name is no offer.
        assert!(!is_offer(
            br#"{"method":"Page.x","params":{"url":"Tandem.passwordSaveOffered"}}"#
        ));
    }

    #[test]
    fn tells_replies_and_offers_apart_without_parsing() {
        let offer = br#"{"method":"Tandem.passwordSaveOffered","params":{"offer":2,"origin":"https://a.test"}}"#;
        assert!(is_offer(offer));
        assert!(!is_reply(offer));
        assert!(is_reply(br#"{"id":5,"result":{}}"#));
        // The patch's error, as Chromium writes it, and DevTools' own.
        let failed = br#"{"error":{"code":-32000,"message":"password call failed"},"id":8}"#;
        assert!(is_reply(failed));
        assert_eq!(
            read(failed),
            Some(Incoming::Reply {
                id: 8,
                result: None
            })
        );
        assert!(is_reply(br#"{"id":6,"error":{"code":-32601}}"#));
        assert!(!is_offer(br#"{"id":5,"result":{}}"#));
        assert!(!is_reply(
            br#"{"method":"Page.loadEventFired","params":{}}"#
        ));
        let huge = format!(r#"{{"id":1,"result":"{}"}}"#, "A".repeat(MAX_MESSAGE));
        assert!(!is_reply(huge.as_bytes()));
    }
}
