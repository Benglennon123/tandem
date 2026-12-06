//! Links loaded ahead in the human's tabs, behind `TANDEM_LINK_AHEAD`.
//!
//! A person rests the pointer on a link and holds the button down before the
//! click lands. The human's tabs get `ahead.js` in each main frame, before the
//! page's scripts run. On a short hover, or on the button going down, it asks
//! Chromium to prefetch the link with a one-URL speculation rule. The click then
//! finds the document fetched or in flight.
//!
//! Chromium's prefetch keeps the guard rails: a GET with the page's cookies and
//! `Sec-Purpose: prefetch`, no scripts run until the click, and a fetch the
//! click never uses is dropped. The script adds its own: same-origin `http` and
//! `https` links only, never one that opens elsewhere or downloads, never an
//! address that looks like it acts (`tandem_core::acting`), never a press with
//! a modifier key, one page at a time. A page whose Content-Security-Policy
//! forbids inline scripts refuses the rule. There the script falls back to a
//! `<link rel=prefetch>`, which the policy allows for the page's own origin.
//! That puts the document in the HTTP cache, so it helps only where the
//! document may be cached.
//!
//! Chromium's prerendering would show the page at once, but Alloy browsers
//! refuse it (`PreloadingDisabled`): CEF's delegate returns that. See
//! `docs/research/instant-prerender.md`.

#[cfg(feature = "cef")]
pub(crate) mod renderer;

#[cfg(feature = "cef")]
use cef::*;
use tandem_core::acting::{ACTION_PAIRS, ACTION_WORDS, ONE_TIME_KEYS};

/// Extra info key holding the mode: the hover delay in ms, or -1 for press only.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.link_ahead";

/// How long the pointer rests on a link before it loads ahead.
const HOVER: u32 = 80;

/// The script, before its lists and delay are filled in.
const TEMPLATE: &str = include_str!("ahead.js");

/// How far ahead links load, from `TANDEM_LINK_AHEAD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Nothing ahead. Unset, `0` or anything unknown.
    Off,
    /// Only once the button goes down on a link: `press`.
    Press,
    /// On a short hover, and on press: `1`.
    Hover,
}

impl Mode {
    /// The mode a `TANDEM_LINK_AHEAD` value asks for.
    pub(crate) fn from_flag(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("1" | "hover") => Self::Hover,
            Some("press") => Self::Press,
            _ => Self::Off,
        }
    }

    /// The mode the app was started with.
    #[cfg_attr(not(feature = "cef"), allow(dead_code))]
    pub(crate) fn current() -> Self {
        Self::from_flag(std::env::var("TANDEM_LINK_AHEAD").ok().as_deref())
    }

    /// The hover delay the script gets, -1 for none, or `None` when off.
    fn hover_ms(self) -> Option<i32> {
        match self {
            Self::Off => None,
            Self::Press => Some(-1),
            Self::Hover => i32::try_from(HOVER).ok(),
        }
    }
}

/// The page's script for a hover delay in ms, -1 for press only.
pub(crate) fn script(hover_ms: i32) -> String {
    let list = |items: &[&str]| serde_json::to_string(items).unwrap_or_else(|_| "[]".into());
    let pairs: Vec<[&str; 2]> = ACTION_PAIRS.iter().map(|(a, b)| [*a, *b]).collect();
    TEMPLATE
        .replace("__WORDS__", &list(ACTION_WORDS))
        .replace(
            "__PAIRS__",
            &serde_json::to_string(&pairs).unwrap_or_else(|_| "[]".into()),
        )
        .replace("__KEYS__", &list(ONE_TIME_KEYS))
        .replace("__HOVER_MS__", &hover_ms.to_string())
}

/// Flags a new human tab for the script, unless the mode is off. Never for a
/// private window.
#[cfg(feature = "cef")]
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>, private: bool) {
    let Some(ms) = Mode::current().hover_ms().filter(|_| !private) else {
        return;
    };
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_int(Some(&CefString::from(EXTRA_KEY)), ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_picks_the_mode() {
        assert_eq!(Mode::from_flag(None), Mode::Off);
        assert_eq!(Mode::from_flag(Some("0")), Mode::Off);
        assert_eq!(Mode::from_flag(Some("yes")), Mode::Off);
        assert_eq!(Mode::from_flag(Some("1")), Mode::Hover);
        assert_eq!(Mode::from_flag(Some(" press ")), Mode::Press);
        assert_eq!(Mode::Off.hover_ms(), None);
        assert_eq!(Mode::Press.hover_ms(), Some(-1));
        assert_eq!(Mode::Hover.hover_ms(), Some(80));
    }

    #[test]
    fn the_script_gets_every_list_and_the_delay() {
        let js = script(80);
        assert!(!js.contains("__"), "a placeholder is left");
        assert!(js.contains("const HOVER_MS = 80;"));
        assert!(js.contains(r#""logout""#));
        assert!(js.contains(r#"["log","out"]"#));
        assert!(js.contains(r#""token""#));
        assert!(script(-1).contains("const HOVER_MS = -1;"));
        assert!(
            js.contains("securitypolicyviolation"),
            "no fallback for a strict policy"
        );
    }
}
