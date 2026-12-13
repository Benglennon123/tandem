//! Page transitions: a page moves into the next one instead of cutting to it.
//!
//! Behind `TANDEM_PAGE_TRANSITIONS`. The human's tabs get `transitions.js` in
//! each main frame of an `http` or `https` page, before the page's scripts run.
//! It adopts `transitions.css`, which turns on cross-document View Transitions
//! for the page's own origin. Chromium then keeps the old page on screen until
//! the new one can render, and the two move together as a push: the new page
//! slides over the old one, from the right forward and the left back, while
//! the old one stays solid and drifts a little, over the brand's `layout`
//! motion. With Reduce Motion it is a short fade.
//!
//! The site's design comes first. A site whose own `@view-transition` rule
//! turns transitions off keeps them off, on the page leaving or the page
//! arriving. A site with its own rule, or that names its own transition types,
//! keeps its own transition and gets none of tandem's motion. A rule in a style
//! sheet from another origin cannot be read, so it goes unseen. Off while an
//! agent holds the tab. A hidden page skips it, and none lasts
//! past `LIMIT_MS`, since a transition whose frames stop leaves an overlay
//! that takes every click, the human's and an agent's. While a page moves,
//! Chromium sends every click to the root, so a press ends the move at once.
//!
//! View Transitions never cross origins, and Chromium skips them on reload and
//! on loads the browser started, such as a typed address.

#[cfg(feature = "cef")]
pub(crate) mod renderer;

#[cfg(feature = "cef")]
use cef::*;

/// Extra info key that flags a browser for the script.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.page_transitions";

/// The longest a transition may hold the page, in ms. Past it the new page
/// shows as it is, so a transition whose frames stopped never keeps the
/// overlay, which takes every click, on the page.
const LIMIT_MS: u32 = 600;

/// The style sheet the script adopts.
const CSS: &str = include_str!("transitions.css");

/// The script with its style sheet in it.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
fn script() -> String {
    include_str!("transitions.js")
        .replace(
            "__CSS__",
            &serde_json::to_string(CSS).unwrap_or_else(|_| "''".into()),
        )
        .replace("__LIMIT_MS__", &LIMIT_MS.to_string())
}

/// Whether a page at `url` gets the script: `http` and `https` only.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
fn page_allows(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Flags a new human tab for the script, when the flag is on.
#[cfg(feature = "cef")]
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>) {
    if !tandem_core::flags::PAGE_TRANSITIONS.is_on() {
        return;
    }
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_bool(Some(&CefString::from(EXTRA_KEY)), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_carries_the_style_sheet_as_a_string() {
        let js = script();
        assert!(!js.contains("__CSS__"));
        assert!(!js.contains("__LIMIT_MS__"));
        assert!(js.contains("@view-transition { navigation: auto; }"));
    }

    #[test]
    fn the_style_sheet_names_only_the_types_the_script_adds() {
        let js = script();
        for kind in ["tandem-forward", "tandem-back"] {
            assert!(CSS.contains(&format!("active-view-transition-type({kind})")));
            assert!(js.contains(&format!("'{kind}'")));
        }
    }

    #[test]
    fn motion_stays_within_the_brand_range() {
        let durations: Vec<u32> = CSS
            .split("ms")
            .filter_map(|part| {
                let digits: String = part
                    .chars()
                    .rev()
                    .take_while(char::is_ascii_digit)
                    .collect();
                digits.chars().rev().collect::<String>().parse().ok()
            })
            .collect();
        assert!(!durations.is_empty());
        assert!(
            durations.iter().all(|ms| (120..=380).contains(ms)),
            "{durations:?}"
        );
    }

    #[test]
    fn the_sites_own_rule_comes_first_on_both_pages() {
        let js = script();
        assert!(js.contains("addEventListener('pageswap'"));
        assert!(js.contains("addEventListener('pagereveal'"));
        assert!(js.contains("CSSViewTransitionRule"));
        assert_eq!(js.matches("own() === 'none'").count(), 1);
        assert!(js.contains("rule === 'none'"));
    }

    #[test]
    fn reduce_motion_has_its_own_rule() {
        assert!(CSS.contains("prefers-reduced-motion: reduce"));
        assert!(CSS.contains("prefers-reduced-motion: no-preference"));
    }

    #[test]
    fn only_web_pages_get_it() {
        assert!(page_allows("https://example.com/"));
        assert!(page_allows("http://localhost:8080/a"));
        assert!(!page_allows("tandem://start"));
        assert!(!page_allows("chrome://settings"));
        assert!(!page_allows("about:blank"));
        assert!(!page_allows("file:///Users/x/a.html"));
    }
}
