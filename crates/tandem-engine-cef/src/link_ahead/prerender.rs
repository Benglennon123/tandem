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
