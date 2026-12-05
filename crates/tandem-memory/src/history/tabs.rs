//! The tab counts the browser last noted, for its memory samples.
//!
//! Tabs live on the main thread and the sampler runs on its own, so the main thread
//! notes the counts here and the sampler reads them.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

/// Tabs open and pages loaded when a sample was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tabs {
    /// Open tabs in every window, loaded or not.
    pub open: usize,
    /// Tabs with a loaded page. Unloaded tabs hold no renderer.
    pub views: usize,
    /// Tab switches since launch, to a tab shown before. Grows only.
    #[serde(default)]
    pub switches: u64,
}

const UNSET: usize = usize::MAX;

static OPEN: AtomicUsize = AtomicUsize::new(UNSET);
static VIEWS: AtomicUsize = AtomicUsize::new(UNSET);
static SWITCHES: AtomicU64 = AtomicU64::new(0);

/// Notes the browser's open tabs and loaded pages now. Later samples carry them.
pub fn note_tabs(open: usize, views: usize) {
    OPEN.store(open, Ordering::Relaxed);
    VIEWS.store(views, Ordering::Relaxed);
}

/// Counts a tab switch. Later samples carry the count since launch.
pub fn note_switch() {
    SWITCHES.fetch_add(1, Ordering::Relaxed);
}

/// The counts last noted, if any were.
pub(crate) fn noted() -> Option<Tabs> {
    let open = OPEN.load(Ordering::Relaxed);
    let views = VIEWS.load(Ordering::Relaxed);
    let switches = SWITCHES.load(Ordering::Relaxed);
    (open != UNSET && views != UNSET).then_some(Tabs {
        open,
        views,
        switches,
    })
}
