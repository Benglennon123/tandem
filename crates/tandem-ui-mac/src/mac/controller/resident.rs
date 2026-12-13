//! Resident apps: hidden tabs on the human's most used sites freeze instead of
//! unloading. Behind `TANDEM_RESIDENT_APPS`, off by default.
//!
//! [`crate::model::resident`] picks the sites and the tabs. This reads history
//! now and then, asks the content source to freeze each tab picked, and marks
//! it in [`crate::model::IdleTabs`]. A tab the source cannot freeze unloads as
//! before. The shell passes the Mac's free memory each minute. While it is
//! short, nothing freezes and frozen tabs unload by their time off screen.

use std::time::SystemTime;

use crate::model::resident::{self as model, ResidentSites};

use super::*;

/// History rows read to pick the sites, most recent first.
const HISTORY_ROWS: usize = 5000;

/// Resident apps as `TANDEM_RESIDENT_APPS` sets them.
pub(super) fn from_env() -> ResidentSites {
    let value = tandem_core::flags::RESIDENT_APPS.value();
    ResidentSites::new(model::count(value.as_deref()))
}

impl State {
    /// The Mac's latest reading: the share of memory it counts as free. When it
    /// runs short, frozen tabs go back to unloading by their time off screen.
    pub(crate) fn set_memory_free(&mut self, free_percent: Option<u8>) {
        if self.resident.set_free(free_percent) {
            let frozen = self.idle.frozen_tabs().count();
            self.idle.unfreeze_all();
            tracing::info!(target: "tandem::perf", what = "resident freeze", frozen, ?free_percent, "memory short, frozen tabs unload as before");
        }
    }

    /// Freezes those of `tabs`, all due to unload, that sit on a site the human
    /// uses most, one per site and up to the limit. Returns the rest, to unload.
    pub(super) fn freeze_resident(&mut self, tabs: Vec<TabId>) -> Vec<TabId> {
        let limit = self.resident.limit();
        if !self.resident.active() || tabs.is_empty() {
            return tabs;
        }
        self.refresh_resident_sites();
        let site_of = |id: TabId| self.browser.tab(id).and_then(|t| model::site(&t.url));
        let frozen: Vec<String> = self.idle.frozen_tabs().filter_map(site_of).collect();
        let picked = model::pick(&tabs, site_of, self.resident.sites(), &frozen, limit);
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        let mut rest = Vec::with_capacity(tabs.len());
        for tab in tabs {
            let freeze = picked.contains(&tab)
                && Some(tab) != mounted
                && !self.is_split_mate(tab)
                && self.pip_tab() != Some(tab);
            if freeze && self.content.freeze_tab(tab) {
                self.idle.frozen(tab);
                tracing::info!(target: "tandem::perf", what = "resident freeze", %tab, "idle tab frozen, not unloaded");
            } else {
                rest.push(tab);
            }
        }
        rest
    }

    /// Picks the most used sites again from history when the last pick is old.
    fn refresh_resident_sites(&mut self) {
        let now = SystemTime::now();
        if !self.resident.stale(now) {
            return;
        }
        let Some(history) = &self.history else {
            return;
        };
        match history.writer().store().recent("", HISTORY_ROWS) {
            Ok(entries) => {
                self.resident.refresh(&entries, now);
                tracing::debug!(sites = self.resident.sites().len(), "resident sites picked");
            }
            Err(error) => tracing::debug!(%error, "resident sites not picked"),
        }
    }
}
