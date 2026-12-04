//! The tab counts the browser last noted, for its memory samples.
//!
//! Tabs live on the main thread and the sampler runs on its own, so the main thread
//! notes the counts here and the sampler reads them.

use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

/// Tabs open and pages loaded when a sample was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tabs {
    /// Open tabs in every window, loaded or not.
    pub open: usize,
    /// Tabs with a loaded page. Unloaded tabs hold no renderer.
    pub views: usize,
}

const UNSET: usize = usize::MAX;

static OPEN: AtomicUsize = AtomicUsize::new(UNSET);
static VIEWS: AtomicUsize = AtomicUsize::new(UNSET);

/// Notes the browser's current tab counts. Later samples carry them.
pub fn note_tabs(tabs: Tabs) {
    OPEN.store(tabs.open, Ordering::Relaxed);
    VIEWS.store(tabs.views, Ordering::Relaxed);
}

/// The counts last noted, if any were.
pub(crate) fn noted() -> Option<Tabs> {
    let open = OPEN.load(Ordering::Relaxed);
    let views = VIEWS.load(Ordering::Relaxed);
    (open != UNSET && views != UNSET).then_some(Tabs { open, views })
}
