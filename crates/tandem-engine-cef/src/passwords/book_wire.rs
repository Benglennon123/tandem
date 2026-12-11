//! The `Tandem.*` messages of the passwords page, which CEF patch 0014 answers, built
//! and read here. Pure, so its tests run without CEF.
//!
//! Only [`password`] reads one, from a reply its caller wipes.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

use serde::{Deserialize, Deserializer};
use serde_json::json;
use zeroize::Zeroizing;

use super::{Listing, NeverSaved, SavedLogin};

/// One call the page makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Call {
    /// Every login and never-saved site, without passwords.
    List,
    /// One login's password.
    Reveal(i32),
    /// Deletes a login.
    Remove(i32),
    /// Puts a deleted login back.
    Restore(i32),
    /// Lets a never-saved site, by its realm, offer again.
    Unblock(String),
}

impl Call {
    /// The message that makes this call.
    pub(super) fn message(&self, id: i32) -> Vec<u8> {
        let (method, params) = match self {
            Self::List => ("Tandem.listPasswords", json!({})),
            Self::Reveal(login) => ("Tandem.revealPasswords", json!({ "login": login })),
            Self::Remove(login) => ("Tandem.removePasswords", json!({ "login": login })),
            Self::Restore(login) => ("Tandem.restorePasswords", json!({ "login": login })),
            Self::Unblock(realm) => ("Tandem.unblockPasswords", json!({ "realm": realm })),
        };
        json!({ "id": id, "method": method, "params": params })
            .to_string()
            .into_bytes()
    }
}

/// How a reply with a result starts.
const RESULT_START: &[u8] = br#"{"id":"#;
/// How an error reply starts, from the patch. Chromium writes keys in order.
const ERROR_START: &[u8] = br#"{"error":"#;
/// An error reply is never longer. Nothing a page chose is in one.
const MAX_ERROR: usize = 2048;

/// The call `message` answers, told without parsing all of it, and whether it is an
/// error. A list may run to megabytes and other replies pass the same observer.
pub(super) fn answers(message: &[u8]) -> Option<(i32, bool)> {
    if let Some(rest) = message.strip_prefix(RESULT_START) {
        let end = rest.iter().position(|b| *b == b',' || *b == b'}')?;
        let id = std::str::from_utf8(&rest[..end])
            .ok()?
            .trim()
            .parse()
            .ok()?;
        return Some((id, rest[end..].starts_with(br#","error""#)));
    }
    #[derive(Deserialize)]
    struct Failed {
        id: i32,
    }
    (message.len() <= MAX_ERROR && message.starts_with(ERROR_START))
        .then(|| serde_json::from_slice::<Failed>(message).ok())
        .flatten()
        .map(|f| (f.id, true))
}

#[derive(Deserialize)]
struct Reply<T> {
    result: T,
}

/// The list in a reply. `Some(None)` when there is no key to open the store with, and
/// `None` when the reply is no list.
pub(super) fn listing(message: &[u8]) -> Option<Option<Listing>> {
    #[derive(Deserialize)]
    struct Raw {
        readable: bool,
        #[serde(default)]
        logins: Vec<SavedLogin>,
        #[serde(default)]
        blocked: Vec<NeverSaved>,
    }
    let raw = serde_json::from_slice::<Reply<Raw>>(message).ok()?.result;
    Some(raw.readable.then_some(Listing {
        logins: raw.logins,
        never: raw.blocked,
    }))
}

/// The password in a reply.
pub(super) fn password(message: &[u8]) -> Option<Zeroizing<String>> {
    fn wiped<'de, D: Deserializer<'de>>(d: D) -> Result<Zeroizing<String>, D::Error> {
        String::deserialize(d).map(Zeroizing::new)
    }
    #[derive(Deserialize)]
    struct Raw {
        #[serde(deserialize_with = "wiped")]
        password: Zeroizing<String>,
    }
    serde_json::from_slice::<Reply<Raw>>(message)
        .ok()
        .map(|r| r.result.password)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_calls() {
        let parse = |c: Call| -> serde_json::Value {
            serde_json::from_slice(&c.message(4)).unwrap_or_else(|e| panic!("{e}"))
        };
        assert_eq!(
            parse(Call::Reveal(9)),
            json!({ "id": 4, "method": "Tandem.revealPasswords", "params": { "login": 9 } })
        );
        assert_eq!(
            parse(Call::Unblock("https://a.test/".into()))["params"]["realm"],
            "https://a.test/"
        );
        // CEF patch 0012 looks for this ending before it parses a message.
        for call in [
            Call::List,
            Call::Reveal(1),
            Call::Remove(1),
            Call::Restore(1),
            Call::Unblock(String::new()),
        ] {
            let method = parse(call)["method"].as_str().map(str::to_owned);
            assert!(method.is_some_and(|m| m.ends_with("Passwords")));
        }
    }

    #[test]
    fn tells_whose_reply_it_is() {
        assert_eq!(answers(br#"{"id":12,"result":{}}"#), Some((12, false)));
        let failed = br#"{"error":{"code":-32000,"message":"password call failed"},"id":8}"#;
        assert_eq!(answers(failed), Some((8, true)));
        let devtools = br#"{"id":6,"error":{"code":-32601,"message":"no method"}}"#;
        assert_eq!(answers(devtools), Some((6, true)));
        assert_eq!(answers(br#"{"method":"Page.x","params":{}}"#), None);
        assert_eq!(answers(b"{\"id\":"), None);
    }

    #[test]
    fn reads_a_list() {
        let reply = br#"{"id":1,"result":{"blocked":[{"origin":"https://b.test","realm":"https://b.test/"}],"logins":[{"id":3,"origin":"https://a.test","username":"ann"}],"readable":true}}"#;
        let list = listing(reply).flatten().unwrap_or_default();
        assert_eq!(list.logins[0].id, 3);
        assert_eq!(list.logins[0].username, "ann");
        assert_eq!(list.never[0].realm, "https://b.test/");
    }

    #[test]
    fn a_store_without_its_key_is_not_an_empty_one() {
        let sealed = br#"{"id":1,"result":{"readable":false}}"#;
        assert_eq!(listing(sealed), Some(None));
        let empty = br#"{"id":1,"result":{"blocked":[],"logins":[],"readable":true}}"#;
        assert_eq!(listing(empty), Some(Some(Listing::default())));
        assert_eq!(listing(br#"{"id":1,"result":{}}"#), None);
    }

    #[test]
    fn reads_a_password_with_anything_in_it() {
        let reply = r#"{"id":2,"result":{"password":"a\"b\\c<\n字"}}"#;
        assert_eq!(
            password(reply.as_bytes()).map(|p| p.to_string()),
            Some("a\"b\\c<\n字".to_owned())
        );
        assert!(password(br#"{"id":2,"result":{}}"#).is_none());
    }
}
