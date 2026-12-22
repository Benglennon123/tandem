//! Live counts of tab pages and Chromium browsers, checked once a minute.
//!
//! Every window's page views own one embedded browser each, so the browsers alive
//! should never outnumber the views. A browser closes a moment after its view goes,
//! so one reading above is normal. Two in a row logs a warning. See
//! docs/performance.md.

use std::cell::RefCell;

use tandem_ui_mac::mac::BrowserWindows;
use tandem_ui_mac::model::{Overcount, PageCounts, live_page_views};

thread_local! {
    /// Browsers against page views, across readings.
    static BROWSERS: RefCell<Overcount> = RefCell::new(Overcount::default());
}

/// Logs the live counts and warns if browsers stayed above their views.
pub(super) fn check(windows: &BrowserWindows) {
    let mut pages = PageCounts::default();
    windows.each(|chrome| pages += chrome.page_counts());
    let browsers = tandem_engine_cef::live::browsers();
    let PageCounts { open, views } = pages;
    tandem_memory::note_tabs(open, views);
    tracing::debug!(
        target: "tandem::perf",
        what = "live",
        open,
        views,
        live_views = live_page_views(),
        embedded = browsers.embedded,
        popups = browsers.popups,
        "live counts"
    );
    let excess = BROWSERS.with(|b| b.borrow_mut().observe(browsers.embedded, views));
    if let Some(excess) = excess {
        tracing::warn!(
            target: "tandem::perf",
            what = "live",
            open,
            views,
            embedded = browsers.embedded,
            excess,
            "browsers outlive their tabs"
        );
    }
}

/// Logs memory around an unload, so the human can see what idle tabs cost.
/// `squeezed` counts the tabs that unloaded under pressure.
pub(super) fn after_unload(unloaded: tandem_ui_mac::model::Unloaded, squeezed: usize) {
    let unloaded = [unloaded.idle, squeezed, unloaded.away];
    if unloaded.iter().all(|n| *n == 0) {
        return;
    }
    if let Err(error) = tandem_memory::log_unload(unloaded, tandem_memory::UNLOAD_SETTLE) {
        tracing::debug!(%error, "memory around unloading will not be logged");
    }
}
