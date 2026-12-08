//! Browsers kept for unloaded tabs, so a tab comes back with its history.
//!
//! With `TANDEM_DISCARD_KEEPS_HISTORY`, an unloaded tab's page is discarded and
//! its browser kept here, out of every window, until the tab is shown again or
//! closes. It holds no more than a live tab would. Shared by every window, as
//! pages are, so a tab dragged to another window still finds its browser. See
//! `tandem_engine_cef::embed::SetAside`.

use std::cell::RefCell;
use std::collections::HashMap;

use tandem_core::TabId;
use tandem_engine_cef::embed::SetAside;

thread_local! {
    /// Main thread only, as pages are.
    static KEPT: RefCell<HashMap<TabId, SetAside>> = RefCell::new(HashMap::new());
}

/// Keeps `tab`'s browser until the tab is shown again.
pub(super) fn keep(tab: TabId, kept: SetAside) {
    KEPT.with(|k| k.borrow_mut().insert(tab, kept));
}

/// True when `tab`'s browser is kept.
pub(super) fn holds(tab: TabId) -> bool {
    KEPT.with(|k| k.borrow().contains_key(&tab))
}

/// Takes `tab`'s kept browser, to show it again.
pub(super) fn take(tab: TabId) -> Option<SetAside> {
    KEPT.with(|k| k.borrow_mut().remove(&tab))
}

/// Chromium would not discard `tab`'s page, so its browser closes, as an
/// unloaded tab's did before.
pub(super) fn refused(tab: TabId) {
    if take(tab).is_some() {
        tracing::info!(%tab, "page not discarded, tab unloaded without its history");
    }
}

/// Closes `tab`'s kept browser, if any.
pub(super) fn forget(tab: TabId) {
    drop(take(tab));
}
