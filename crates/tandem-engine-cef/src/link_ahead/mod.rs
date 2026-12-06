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

/// Extra info key holding the hover delay in ms, or -1 for press only.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.link_ahead";
/// Extra info key set when only a slow pointer counts as resting.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const INTENT_KEY: &str = "tandem.link_ahead.intent";
/// Extra info key set when the hover counts only on a slow network.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const SLOW_KEY: &str = "tandem.link_ahead.slow";

/// How long the pointer rests on a link before it loads ahead, by default.
const HOVER: i32 = 80;
/// The longest hover delay a flag value may ask for.
const MAX_HOVER: i32 = 2000;

/// The script, before its lists and delay are filled in.
const TEMPLATE: &str = include_str!("ahead.js");

/// How far ahead links load, from `TANDEM_LINK_AHEAD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Nothing ahead. Unset, `0` or anything unknown.
    Off,
    /// Only once the button goes down on a link: `press`.
    Press,
    /// After the pointer rests this many ms on a link, and on press: `1` for
    /// 80 ms, or `hover:N`.
    Hover(i32),
    /// After the pointer rests this many ms on a link without moving fast,
    /// and on press: `intent` for 80 ms, or `intent:N`.
    Intent(i32),
    /// On press, and after the pointer rests this many ms on a link only
    /// where a press would not leave time for the fetch: `auto` for 80 ms, or
    /// `auto:N`.
    Auto(i32),
}

impl Mode {
    /// The mode a `TANDEM_LINK_AHEAD` value asks for.
    pub(crate) fn from_flag(value: Option<&str>) -> Self {
        let value = value.map(str::trim).unwrap_or_default();
        let ms = |rest: &str| {
            rest.parse::<i32>()
                .ok()
                .filter(|ms| (0..=MAX_HOVER).contains(ms))
        };
        match value.split_once(':') {
            None if value == "1" || value == "hover" => Self::Hover(HOVER),
            None if value == "intent" => Self::Intent(HOVER),
            None if value == "auto" => Self::Auto(HOVER),
            None if value == "press" => Self::Press,
            Some(("hover", rest)) => ms(rest).map_or(Self::Off, Self::Hover),
            Some(("intent", rest)) => ms(rest).map_or(Self::Off, Self::Intent),
            Some(("auto", rest)) => ms(rest).map_or(Self::Off, Self::Auto),
            _ => Self::Off,
        }
    }

    /// The mode the app was started with.
    #[cfg_attr(not(feature = "cef"), allow(dead_code))]
    pub(crate) fn current() -> Self {
        Self::from_flag(std::env::var("TANDEM_LINK_AHEAD").ok().as_deref())
    }

    /// What the script gets, or `None` when off.
    fn trigger(self) -> Option<Trigger> {
        let hover = |hover_ms| Trigger {
            hover_ms,
            ..Trigger::default()
        };
        match self {
            Self::Off => None,
            Self::Press => Some(hover(-1)),
            Self::Hover(ms) => Some(hover(ms)),
            Self::Intent(ms) => Some(Trigger {
                intent: true,
                ..hover(ms)
            }),
            Self::Auto(ms) => Some(Trigger {
                slow_only: true,
                ..hover(ms)
            }),
        }
    }
}

/// When the script loads a link ahead, besides a press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Trigger {
    /// How long the pointer rests on a link first, in ms. -1 for never.
    pub(crate) hover_ms: i32,
    /// Only rest counts: each fast move on the link starts the wait again.
    pub(crate) intent: bool,
    /// The hover counts only when the network's round trip is too slow for
    /// a press to finish the fetch before the button comes up.
    pub(crate) slow_only: bool,
}

/// The page's script for `trigger`.
pub(crate) fn script(trigger: Trigger) -> String {
    let list = |items: &[&str]| serde_json::to_string(items).unwrap_or_else(|_| "[]".into());
    let pairs: Vec<[&str; 2]> = ACTION_PAIRS.iter().map(|(a, b)| [*a, *b]).collect();
    TEMPLATE
        .replace("__WORDS__", &list(ACTION_WORDS))
        .replace(
            "__PAIRS__",
            &serde_json::to_string(&pairs).unwrap_or_else(|_| "[]".into()),
        )
        .replace("__KEYS__", &list(ONE_TIME_KEYS))
        .replace("__HOVER_MS__", &trigger.hover_ms.to_string())
        .replace("__INTENT__", if trigger.intent { "true" } else { "false" })
        .replace(
            "__SLOW_ONLY__",
            if trigger.slow_only { "true" } else { "false" },
        )
}

/// Flags a new human tab for the script, unless the mode is off. Never for a
/// private window.
#[cfg(feature = "cef")]
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>, private: bool) {
    let Some(trigger) = Mode::current().trigger().filter(|_| !private) else {
        return;
    };
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_int(Some(&CefString::from(EXTRA_KEY)), trigger.hover_ms);
        if trigger.intent {
            extra.set_bool(Some(&CefString::from(INTENT_KEY)), 1);
        }
        if trigger.slow_only {
            extra.set_bool(Some(&CefString::from(SLOW_KEY)), 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hover(ms: i32) -> Trigger {
        Trigger {
            hover_ms: ms,
            ..Trigger::default()
        }
    }

    #[test]
    fn the_flag_picks_the_mode() {
        assert_eq!(Mode::from_flag(None), Mode::Off);
        assert_eq!(Mode::from_flag(Some("0")), Mode::Off);
        assert_eq!(Mode::from_flag(Some("yes")), Mode::Off);
        assert_eq!(Mode::from_flag(Some("1")), Mode::Hover(80));
        assert_eq!(Mode::from_flag(Some(" press ")), Mode::Press);
        assert_eq!(Mode::from_flag(Some("hover:200")), Mode::Hover(200));
        assert_eq!(Mode::from_flag(Some("intent")), Mode::Intent(80));
        assert_eq!(Mode::from_flag(Some("intent:40")), Mode::Intent(40));
        assert_eq!(Mode::from_flag(Some("auto")), Mode::Auto(80));
        assert_eq!(Mode::from_flag(Some("auto:120")), Mode::Auto(120));
        assert_eq!(Mode::from_flag(Some("hover:-5")), Mode::Off);
        assert_eq!(Mode::from_flag(Some("hover:99999")), Mode::Off);
        assert_eq!(Mode::from_flag(Some("hover:x")), Mode::Off);
        assert_eq!(Mode::Off.trigger(), None);
        assert_eq!(Mode::Press.trigger(), Some(hover(-1)));
        assert_eq!(Mode::Hover(80).trigger(), Some(hover(80)));
        assert_eq!(
            Mode::Intent(40).trigger(),
            Some(Trigger {
                intent: true,
                ..hover(40)
            })
        );
        assert_eq!(
            Mode::Auto(80).trigger(),
            Some(Trigger {
                slow_only: true,
                ..hover(80)
            })
        );
    }

    #[test]
    fn the_script_gets_every_list_and_the_delay() {
        let js = script(hover(80));
        assert!(!js.contains("__"), "a placeholder is left");
        assert!(js.contains("const HOVER_MS = 80;"));
        assert!(js.contains("const INTENT = false;"));
        assert!(js.contains("const SLOW_ONLY = false;"));
        assert!(js.contains(r#""logout""#));
        assert!(js.contains(r#"["log","out"]"#));
        assert!(js.contains(r#""token""#));
        assert!(script(hover(-1)).contains("const HOVER_MS = -1;"));
        let intent = script(Trigger {
            intent: true,
            ..hover(40)
        });
        assert!(intent.contains("const INTENT = true;"));
        assert!(
            js.contains("securitypolicyviolation"),
            "no fallback for a strict policy"
        );
    }
}
