//! Links loaded ahead in the human's tabs. See ADR 0062 and ADR 0064.
//!
//! A person rests the pointer on a link and holds the button down before the
//! click lands. The human's tabs get `ahead.js` in each main frame of a page
//! that allows it (`rules::page_allows`), before the page's scripts run. When
//! the button goes down on a link, and after an 80 ms hover where the network
//! is too slow for a press alone, it asks Chromium to prefetch the link with a
//! one-URL speculation rule. The click then finds the document fetched or in
//! flight.
//!
//! Chromium's prefetch keeps the guard rails: a GET with the page's cookies and
//! `Sec-Purpose: prefetch`, no scripts run until the click, and a fetch the
//! click never uses is dropped. The script adds its own, the link rules of
//! `rules::address`: same-origin `http` and `https` links only, never one that
//! opens elsewhere, downloads, says it acts or carries a secret, never a press
//! with a modifier key, one page at a time. A page whose Content-Security-Policy
//! forbids inline scripts refuses the rule. There the script falls back to a
//! `<link rel=prefetch>`, which the policy allows for the page's own origin.
//!
//! The script also prerenders a link the pointer rests on for 120 ms, or
//! presses, so the click shows a page already laid out. See `prerender`.
//!
//! Never in a private window, and off while an agent holds the tab: `browser`
//! tells the renderer, which flips the script's switch. Before it prerenders,
//! the script asks `browser` whether the tab would open the link in a new tab,
//! as a pinned tab does. Then it only prefetches.
//!
//! A page that routes its own links, as YouTube and GitHub do, loads nothing
//! ahead once it is seen doing so. See `routes`.

#[cfg(feature = "cef")]
pub(crate) mod browser;
pub(crate) mod prerender;
#[cfg(feature = "cef")]
pub(crate) mod renderer;
pub(crate) mod routes;
pub(crate) mod rules;

#[cfg(feature = "cef")]
use cef::*;
use tandem_core::acting::{ACTION_PAIRS, ACTION_WORDS, ONE_TIME_KEYS, SECRET_RUN};

/// Extra info key set on a human tab that loads links ahead.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.link_ahead";
/// Process message telling the renderer whether an agent holds the tab. Its
/// one argument is a bool.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const HELD_MESSAGE: &str = "tandem.link_ahead.held";
/// Process message asking the browser process whether a link may be
/// prerendered. Its one argument is the link.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const ASK_MESSAGE: &str = "tandem.link_ahead.ask";
/// The answer: the link, whether it may be prerendered, and whether its site
/// routes its own links.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const ANSWER_MESSAGE: &str = "tandem.link_ahead.answer";
/// Process message telling the browser process a page routed a link itself.
/// Its one argument is the page's address.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const ROUTES_MESSAGE: &str = "tandem.link_ahead.routes";

/// Name of the native function the renderer gives the script, for the browser
/// side route. The script takes it and deletes it before the
/// page's scripts run.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const NATIVE: &str = "__tandemLinkAhead";

/// The script, before its lists are filled in.
const TEMPLATE: &str = include_str!("ahead.js");

/// The page's script. It evaluates to a function that turns it on or off, or
/// takes the answer to whether a link may be prerendered.
pub(crate) fn script() -> String {
    let list = |items: &[&str]| serde_json::to_string(items).unwrap_or_else(|_| "[]".into());
    let pairs: Vec<[&str; 2]> = ACTION_PAIRS.iter().map(|(a, b)| [*a, *b]).collect();
    TEMPLATE
        .replace("__WORDS__", &list(ACTION_WORDS))
        .replace(
            "__PAIRS__",
            &serde_json::to_string(&pairs).unwrap_or_else(|_| "[]".into()),
        )
        .replace("__KEYS__", &list(ONE_TIME_KEYS))
        .replace("__SECRET_RUN__", &SECRET_RUN.to_string())
        .replace("__FILES__", &list(rules::FILE_TYPES))
        .replace("__OPT_OUT__", &list(rules::OPT_OUT_CLASSES))
        .replace(
            "__NATIVE__",
            &serde_json::to_string(NATIVE).unwrap_or_default(),
        )
}

/// Flags a new human tab for the script, and lets the patched CEF prerender in
/// it. Never for a private window.
#[cfg(feature = "cef")]
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>, private: bool) {
    if private {
        return;
    }
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_bool(Some(&CefString::from(EXTRA_KEY)), 1);
        extra.set_bool(Some(&CefString::from(prerender::EXTRA_KEY)), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_gets_every_list() {
        let js = script();
        let left = js
            .split("__")
            .skip(1)
            .any(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()));
        assert!(!left, "a placeholder is left");
        assert!(js.contains(r#""logout""#));
        assert!(js.contains(r#"["mark","read"]"#));
        assert!(js.contains(r#""signature""#));
        assert!(js.contains(r#""dmg""#));
        assert!(js.contains(r#""no-prefetch""#));
        assert!(js.contains("const SECRET_RUN = 16;"));
        assert!(js.contains(r#"const NATIVE = "__tandemLinkAhead";"#));
        assert!(
            js.contains("securitypolicyviolation"),
            "no fallback for a strict policy"
        );
        assert!(
            js.contains("'currententrychange'"),
            "a page that routes its own links is not noticed"
        );
    }

    /// The script checks every attribute `rules::Link` holds.
    #[test]
    fn the_script_reads_what_the_rules_read() {
        let js = script();
        for needle in [
            "'download'",
            "base[target]",
            "'data-method'",
            "'data-turbo-method'",
            "'data-confirm'",
            "'data-turbo-confirm'",
            "'onclick'",
            "'role'",
            "'nofollow'",
            "saveData",
        ] {
            assert!(js.contains(needle), "the script misses {needle}");
        }
    }
}
