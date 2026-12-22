//! The `Tandem.*` passkey messages CEF patch 0030 answers, built and read here. Pure, so
//! its tests run without CEF.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use serde::Deserialize;
use serde_json::json;

/// How the question starts. Chromium writes a message's keys in order, so nothing a site
/// chose comes before it.
const ASKED_START: &[u8] = br#"{"method":"Tandem.passkeyAsked","#;

/// Turns passkeys on or off in a tab.
pub(super) fn set(id: i32, enabled: bool) -> Vec<u8> {
    json!({ "id": id, "method": "Tandem.setPasskeys", "params": { "enabled": enabled } })
        .to_string()
        .into_bytes()
}

/// Answers whether request `request` may start.
pub(super) fn answer(id: i32, request: i32, allow: bool) -> Vec<u8> {
    json!({
        "id": id,
        "method": "Tandem.answerPasskey",
        "params": { "request": request, "allow": allow },
    })
    .to_string()
    .into_bytes()
}

#[derive(Deserialize)]
struct Asked {
    params: Params,
}

#[derive(Deserialize)]
struct Params {
    request: i32,
}

/// The request Chromium asks about. `None` for any other message, which is told from its
/// first bytes.
pub(super) fn asked(message: &[u8]) -> Option<i32> {
    if !message.starts_with(ASKED_START) {
        return None;
    }
    let Asked { params } = serde_json::from_slice(message).ok()?;
    Some(params.request)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn calls_carry_their_method_and_params() {
        let set: Value = serde_json::from_slice(&set(3, true)).unwrap();
        assert_eq!(
            set,
            json!({ "id": 3, "method": "Tandem.setPasskeys", "params": { "enabled": true } })
        );
        let answer: Value = serde_json::from_slice(&answer(4, 7, false)).unwrap();
        assert_eq!(
            answer,
            json!({
                "id": 4,
                "method": "Tandem.answerPasskey",
                "params": { "request": 7, "allow": false },
            })
        );
    }

    #[test]
    fn reads_only_the_question() {
        assert_eq!(
            asked(br#"{"method":"Tandem.passkeyAsked","params":{"request":2}}"#),
            Some(2)
        );
        for other in [
            br#"{"id":1,"result":{"passkeys":true}}"#.as_slice(),
            br#"{"method":"Tandem.fedcmClosed","params":{"request":2}}"#,
            br#"{"method":"Tandem.passkeyAsked","params":{}}"#,
            b"",
        ] {
            assert_eq!(asked(other), None);
        }
    }

    /// The patch and this module must name the same methods. The patch is C++ in another
    /// tree, so nothing else would notice.
    #[test]
    fn the_patch_answers_these_methods() {
        let patch = include_str!(
            "../../../../scripts/release/cef-patches/0030-passkeys-only-where-the-human-asks.patch"
        );
        for method in [
            "Tandem.setPasskeys",
            "Tandem.answerPasskey",
            "Tandem.passkeyAsked",
        ] {
            assert!(patch.contains(&format!("\"{method}\"")), "{method}");
        }
        assert!(patch.contains("return !hook || !hook(contents, quiet);"));
    }
}
