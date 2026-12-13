//! How each page the human waited on was served: loaded ahead, prerendered,
//! prefetched, from the back/forward cache, under a frame, from the HTTP cache,
//! over a warm connection or a cold one.
//!
//! The content source tells this module as pages load ahead, tabs show, frames
//! cover them, documents commit and pages report their loads, and the engine
//! reports each back or forward step. `tandem_responsiveness::served::Serving`
//! joins them per tab. Each page counts once, in the responsiveness tally, which
//! goes to the daily file, `just responsiveness` and the `pages_served`
//! telemetry event. Private windows and agents' pages are left out by the
//! callers. See docs/performance.md, Pages served.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use tandem_core::TabId;
use tandem_responsiveness::served::{Hit, Serving};
use tandem_responsiveness::{PageLoad, Served, recorder};

thread_local! {
    /// Every normal window's tabs. Main thread only.
    static SERVING: RefCell<Serving<TabId>> = RefCell::new(Serving::default());
}

fn with<R>(f: impl FnOnce(&mut Serving<TabId>) -> R) -> R {
    SERVING.with(|s| f(&mut s.borrow_mut()))
}

fn count(tab: TabId, hit: Option<Hit>) {
    let Some(hit) = hit else { return };
    let wait_ms = hit
        .wait
        .map(|w| u64::try_from(w.as_millis()).unwrap_or(u64::MAX));
    tracing::debug!(
        target: "tandem::perf",
        what = "page served",
        %tab,
        served = hit.served.name(),
        wait_ms,
        "counted"
    );
    recorder::record_served(hit.served, hit.wait);
}

/// The command bar started loading its top match ahead in hidden `tab`.
pub(super) fn ahead_from_command_bar(tab: TabId) {
    with(|s| s.ahead(tab, Served::AheadCommandbar));
}

/// An unloaded `tab` started loading again while the pointer rested on its row.
pub(super) fn ahead_on_hover(tab: TabId) {
    with(|s| s.ahead(tab, Served::AheadHover));
}

/// A last frame or a picture now covers `tab` while its page loads.
pub(crate) fn covered(tab: TabId) {
    with(|s| s.covered(tab));
}

/// A navigation in `tab` replaced a covered one without a cover of its own.
pub(crate) fn uncovered(tab: TabId) {
    with(|s| s.uncovered(tab));
}

/// `tab` stopped loading.
pub(super) fn stopped(tab: TabId) {
    with(|s| s.stopped(tab));
}

/// `tab` came on screen.
pub(super) fn shown(tab: TabId) {
    let hit = with(|s| s.shown(tab, Instant::now()));
    count(tab, hit);
}

/// `tab`'s main frame committed a document.
pub(super) fn committed(tab: TabId) {
    let hit = with(|s| s.committed(tab, Instant::now()));
    count(tab, hit);
}

/// A back or forward step in `tab` ended.
pub(super) fn step(tab: TabId, cached: bool, commit: Duration) {
    let hit = with(|s| s.step(tab, cached, commit));
    count(tab, hit);
}

/// `tab`'s page reported its load.
pub(super) fn reported(tab: TabId, load: &PageLoad) {
    let hit = with(|s| s.report(tab, load));
    count(tab, hit);
}

/// `tab`'s load failed.
pub(super) fn failed(tab: TabId) {
    with(|s| s.failed(tab));
}

/// `tab` closed, gave its page back, or an agent took it.
pub(super) fn closed(tab: TabId) {
    with(|s| s.closed(tab));
}
