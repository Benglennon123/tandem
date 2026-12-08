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
//! layout and paint wait for the click. `TANDEM_PRERENDER_EARLY_PAINT=1` turns
//! on Chromium's `EARLY_PAINT_FEATURE`, which runs them at DOMContentLoaded.
//! `cef-patches/0010-paint-prerendered-pages-early.patch` makes speculation
//! rules ask for it. See `docs/research/instant-everything/activation-paint.md`.
//!
//! Raster, draw and swap of that first frame still wait for the click.
//! `TANDEM_PRERENDER_RASTER_AHEAD=1` also turns on `RASTER_AHEAD_FEATURES`,
//! from `cef-patches/0011-raster-prerendered-pages-ahead.patch`, which give the
//! hidden page a compositor and keep it rastered. It implies early paint. See
//! `docs/research/instant-everything/raster-ahead.md`.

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

/// The features of CEF patch 0011 that raster a prerendered page's first
/// viewport before the click: one in the browser, one in the renderer.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const RASTER_AHEAD_FEATURES: [&str; 2] =
    ["TandemRasterAheadCompositor", "TandemRasterAheadVisible"];

/// The browser switches prerendering needs: `SWITCH`, with `early_paint` the
/// feature that paints a prerendered page before the click, and with
/// `raster_ahead` that feature and the ones that raster it too.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) fn switches(early_paint: bool, raster_ahead: bool) -> Vec<Switch> {
    let mut switches = vec![Switch {
        name: SWITCH.to_owned(),
        value: None,
    }];
    let mut features = Vec::new();
    if early_paint || raster_ahead {
        features.push(EARLY_PAINT_FEATURE);
    }
    if raster_ahead {
        features.extend(RASTER_AHEAD_FEATURES);
    }
    if !features.is_empty() {
        switches.push(Switch {
            name: "enable-features".to_owned(),
            value: Some(features.join(",")),
        });
    }
    switches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_paint_adds_its_feature() {
        assert_eq!(switches(false, false).len(), 1);
        let on = switches(true, false);
        assert_eq!(on[0].name, SWITCH);
        assert_eq!(on[1].name, "enable-features");
        assert_eq!(on[1].value.as_deref(), Some(EARLY_PAINT_FEATURE));
    }

    #[test]
    fn early_paint_merges_with_the_other_features() {
        let merged = crate::switches::for_browser(Vec::new(), switches(true, false));
        let enabled = merged
            .iter()
            .find(|s| s.name == "enable-features")
            .and_then(|s| s.value.clone())
            .unwrap_or_default();
        assert!(enabled.contains(EARLY_PAINT_FEATURE));
        assert!(enabled.contains("BackForwardCacheSize"));
    }

    #[test]
    fn raster_ahead_implies_early_paint() {
        let merged = crate::switches::for_browser(Vec::new(), switches(false, true));
        let enabled = merged
            .iter()
            .find(|s| s.name == "enable-features")
            .and_then(|s| s.value.clone())
            .unwrap_or_default();
        assert!(enabled.contains(EARLY_PAINT_FEATURE));
        for feature in RASTER_AHEAD_FEATURES {
            assert!(enabled.contains(feature));
        }
    }
}
