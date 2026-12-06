//! Notices when a human tab starts a sign-in that may reach a phone or a security
//! key nearby, so the app can ask macOS for Bluetooth first.
//!
//! Chromium runs WebAuthn itself when the passkey bridge is off (see ADR 0011). A
//! phone (the QR code flow, called hybrid) and many security keys talk over
//! Bluetooth, and macOS shows its Bluetooth prompt only when an app asks. Chromium
//! does not ask, and CEF has no WebAuthn hook, so without this the page waits on
//! "Connecting" for good.
//!
//! The human's tabs get `watch.js` in every frame before page scripts run. It wraps
//! `navigator.credentials.create` and `get`, sends a summary of each `publicKey`
//! request, and runs the request unchanged. The browser process decides with
//! [`may_reach_nearby`] and raises [`crate::embed::PageEvent::NearbySignIn`], unless
//! the page is loading ahead. The app asks macOS only for the focused page in front.
//! Agents' tabs never get the script. Tabs with the passkey bridge do not need it,
//! since the system sheet reaches phones and keys on its own.

#[cfg(feature = "cef")]
pub(crate) mod renderer;

#[cfg(feature = "cef")]
use cef::*;
use serde::Deserialize;

/// Extra info key that flags a browser for the script.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.nearby";

/// The renderer's message: the request summary as JSON.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const START_MESSAGE: &str = "tandem.nearby.start";

/// The script.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const SCRIPT: &str = include_str!("watch.js");

/// Flags a new human tab for the script, unless the passkey bridge handles WebAuthn.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>) {
    if crate::passkeys::installed() {
        return;
    }
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_bool(Some(&CefString::from(EXTRA_KEY)), 1);
    }
}

/// Reads a start message from a renderer. Returns `None` when the message is
/// another one, `Some(None)` when there is nothing to ask, and the asking frame's
/// and the main frame's URLs when the request may reach a phone or a key nearby.
///
/// The URLs are the browser process's own, never the page's. A page loading ahead
/// is refused with [`crate::ahead::Holdback::Passkey`], so the chrome drops it. The
/// app decides the rest with its sign-in gate.
#[cfg(feature = "cef")]
pub(crate) fn on_process_message(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
) -> Option<Option<(String, String)>> {
    let message = message?;
    if CefString::from(&message.name()).to_string() != START_MESSAGE {
        return None;
    }
    let json = message
        .argument_list()
        .map(|args| CefString::from(&args.string(0)).to_string())
        .unwrap_or_default();
    let (Some(browser), Some(frame)) = (browser, frame) else {
        return Some(None);
    };
    if !may_reach_nearby(&json)
        || crate::ahead::refuse(browser.identifier(), crate::ahead::Holdback::Passkey)
    {
        return Some(None);
    }
    let url_of = |f: &Frame| CefString::from(&f.url()).to_string();
    let top_url = browser.main_frame().map(|f| url_of(&f)).unwrap_or_default();
    Some(Some((url_of(frame), top_url)))
}

/// What the script reports about one `publicKey` request.
#[derive(Debug, Deserialize)]
struct Summary {
    /// `create` or `get`.
    kind: String,
    /// The request's `mediation`, such as `conditional` for passkey autofill.
    mediation: Option<String>,
    /// `authenticatorSelection.authenticatorAttachment`, for `create`.
    attachment: Option<String>,
    /// The request's `hints`.
    #[serde(default)]
    hints: Vec<String>,
    /// The transports of each listed credential: `allowCredentials` for `get`,
    /// `excludeCredentials` for `create`.
    #[serde(default)]
    transports: Vec<Vec<String>>,
}

/// True when a request, as the script summed it up in `json`, may use a phone or a
/// security key nearby. Errs toward true: an unneeded ask costs one prompt, a missed
/// one leaves the page stuck.
///
/// It is false for passkey autofill, which waits quietly until the human picks a
/// passkey, for a request only the Mac itself can answer, and for a summary that
/// does not parse.
#[must_use]
pub fn may_reach_nearby(json: &str) -> bool {
    let Ok(s) = serde_json::from_str::<Summary>(json) else {
        return false;
    };
    if s.mediation.as_deref() == Some("conditional") {
        return false;
    }
    let this_mac_only = match s.kind.as_str() {
        "create" => s.attachment.as_deref() == Some("platform"),
        // Every allowed credential lives on this Mac.
        "get" => {
            !s.transports.is_empty()
                && s.transports
                    .iter()
                    .all(|t| !t.is_empty() && t.iter().all(|t| t == "internal"))
        }
        _ => return false,
    };
    let hints_this_mac = !s.hints.is_empty() && s.hints.iter().all(|h| h == "client-device");
    !(this_mac_only || hints_this_mac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_sign_ins_may_reach_a_phone() {
        assert!(may_reach_nearby(r#"{"kind":"get"}"#));
        assert!(may_reach_nearby(r#"{"kind":"create","attachment":null}"#));
        assert!(may_reach_nearby(
            r#"{"kind":"create","attachment":"cross-platform"}"#
        ));
        assert!(may_reach_nearby(
            r#"{"kind":"get","mediation":"required","transports":[["hybrid","internal"]]}"#
        ));
    }

    #[test]
    fn credentials_without_transports_may_be_anywhere() {
        assert!(may_reach_nearby(r#"{"kind":"get","transports":[[]]}"#));
        assert!(may_reach_nearby(
            r#"{"kind":"get","transports":[["internal"],["usb","ble"]]}"#
        ));
    }

    #[test]
    fn this_mac_only_does_not_ask() {
        assert!(!may_reach_nearby(
            r#"{"kind":"create","attachment":"platform"}"#
        ));
        assert!(!may_reach_nearby(
            r#"{"kind":"get","transports":[["internal"],["internal"]]}"#
        ));
        assert!(!may_reach_nearby(
            r#"{"kind":"get","hints":["client-device"]}"#
        ));
        assert!(may_reach_nearby(
            r#"{"kind":"get","hints":["hybrid","client-device"]}"#
        ));
    }

    #[test]
    fn autofill_waits_for_the_human() {
        assert!(!may_reach_nearby(
            r#"{"kind":"get","mediation":"conditional"}"#
        ));
    }

    #[test]
    fn junk_does_not_ask() {
        assert!(!may_reach_nearby(""));
        assert!(!may_reach_nearby("{}"));
        assert!(!may_reach_nearby(r#"{"kind":"store"}"#));
    }

    #[test]
    fn the_script_reads_and_deletes_its_one_native_function() {
        assert!(SCRIPT.contains("globalThis.__tandemNearbySignIn"));
        assert!(SCRIPT.contains("delete globalThis.__tandemNearbySignIn"));
        for secret in [".challenge", ".user", "d.id", ".rpId"] {
            assert!(!SCRIPT.contains(secret), "never reads {secret}");
        }
    }
}
