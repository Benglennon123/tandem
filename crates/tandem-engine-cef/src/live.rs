//! Live counts of Chromium browsers, for catching ones that never close.
//!
//! A browser counts from `on_after_created` to `on_before_close`. Embedded
//! browsers are tab pages. Popups are script popups, one native window each.
//! Every change logs at debug under `tandem::perf` as `what=cef browsers`.
//! See docs/performance.md.

use tandem_core::LiveCount;

/// Embedded browsers, one per loaded tab page.
static EMBEDDED: LiveCount = LiveCount::new();
/// Popup browsers, each in its own window.
static POPUPS: LiveCount = LiveCount::new();

/// How many browsers are alive now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveBrowsers {
    /// Embedded browsers: tab pages and Glances.
    pub embedded: usize,
    /// Popup browsers, one window each.
    pub popups: usize,
}

/// The live counts now. Cheap: two atomic loads.
#[must_use]
pub fn browsers() -> LiveBrowsers {
    LiveBrowsers {
        embedded: EMBEDDED.get(),
        popups: POPUPS.get(),
    }
}

/// The kind of browser that opened or closed.
#[cfg(all(feature = "cef", target_os = "macos"))]
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    /// A tab page.
    Embedded,
    /// A script popup.
    Popup,
}

/// Counts a browser that arrived.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn opened(kind: Kind) {
    counter(kind).add(1);
    log(kind, "browser opened");
}

/// Counts a browser that finished closing.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn closed(kind: Kind) {
    counter(kind).sub(1);
    log(kind, "browser closed");
}

#[cfg(all(feature = "cef", target_os = "macos"))]
fn counter(kind: Kind) -> &'static LiveCount {
    match kind {
        Kind::Embedded => &EMBEDDED,
        Kind::Popup => &POPUPS,
    }
}

#[cfg(all(feature = "cef", target_os = "macos"))]
fn log(kind: Kind, change: &'static str) {
    let LiveBrowsers { embedded, popups } = browsers();
    tracing::debug!(
        target: "tandem::perf",
        what = "cef browsers",
        ?kind,
        embedded,
        popups,
        "{change}"
    );
}
