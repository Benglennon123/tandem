//! Prerendering links. See ADR 0064.
//!
//! Link ahead's script prerenders a link once the pointer has rested on it for
//! 120 ms, or on press, as well as prefetching it. Chromium refuses that in
//! Alloy browsers. `cef-patches/0005-prerender-links-on-hover.patch` allows it
//! with `SWITCH`, only in a browser whose extra info has `EXTRA_KEY`: the
//! human's tabs, never a private window or an agent's tab. A page whose
//! Content-Security-Policy refuses the inline rule sends the link to the
//! browser process instead, where the patched CEF adds the speculation
//! candidates itself (`SPECULATION_MESSAGE`).
//!
//! A click on a prerendered link skips the navigation checks, `OnBeforeBrowse`
//! among them. So the script asks the browser process first, which answers
//! from the same start page check: a pinned tab or an Essential opens most
//! links in a new tab, and never prerenders those. See `browser`.
//!
//! A prerendered page is hidden, so it gets no frames, and its first style,
//! layout and paint wait for the click. Chromium's `EARLY_PAINT_FEATURE` runs
//! them at DOMContentLoaded. It is on unless `TANDEM_PRERENDER_EARLY_PAINT=0`.
//! `cef-patches/0010-paint-prerendered-pages-early.patch` makes speculation
//! rules ask for it. See `docs/research/instant-everything/activation-paint.md`.

use crate::switches::Switch;

/// The switch the patched CEF reads.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const SWITCH: &str = "enable-cef-prerender";

/// Extra info key that lets a browser prerender, read by the patched CEF and
/// by the renderer.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const EXTRA_KEY: &str = "cef.prerender";

/// Process message the patched CEF reads in the browser process: the link to
/// load ahead, empty to drop it, and whether to prerender it.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const SPECULATION_MESSAGE: &str = "cef-speculation";

/// The Chromium feature that lays out and paints a prerendered page at
/// DOMContentLoaded. Speculation rules use it only with CEF patch 0010.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const EARLY_PAINT_FEATURE: &str = "Prerender2EarlyDocumentLifecycleUpdate";

/// The browser switches prerendering needs: `SWITCH`, and with `early_paint`
/// the feature that paints a prerendered page before the click.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) fn switches(early_paint: bool) -> Vec<Switch> {
    let mut switches = vec![Switch {
        name: SWITCH.to_owned(),
        value: None,
    }];
    if early_paint {
        switches.push(Switch {
            name: "enable-features".to_owned(),
            value: Some(EARLY_PAINT_FEATURE.to_owned()),
        });
    }
    switches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_paint_adds_its_feature() {
        assert_eq!(switches(false).len(), 1);
        let on = switches(true);
        assert_eq!(on[0].name, SWITCH);
        assert_eq!(on[1].name, "enable-features");
        assert_eq!(on[1].value.as_deref(), Some(EARLY_PAINT_FEATURE));
    }

    #[test]
    fn early_paint_merges_with_the_other_features() {
        let merged = crate::switches::for_browser(Vec::new(), switches(true));
        let enabled = merged
            .iter()
            .find(|s| s.name == "enable-features")
            .and_then(|s| s.value.clone())
            .unwrap_or_default();
        assert!(enabled.contains(EARLY_PAINT_FEATURE));
        assert!(enabled.contains("BackForwardCacheSize"));
    }
}
