//! Idle tab unloading: tabs off screen too long give their page back.
//!
//! [`crate::model::unload`] picks the tabs. This drops their page views and tells
//! the content source, which closes the browser. The tab keeps its title, favicon
//! and URL in the sidebar. Selecting it asks the source for a new view, which loads
//! the URL again.
//!
//! Under memory pressure, [`State::unload_largest_tabs`] unloads the hidden tabs
//! whose pages hold the most memory first. With `TANDEM_ONE_LIVE_PAGE`, quiet
//! hidden tabs unload soon, see [`crate::model::IdleTabs::due_soon`]. With
//! `TANDEM_RESIDENT_APPS`, tabs on the most used sites freeze instead, see
//! [`super::resident`].

use std::collections::HashMap;

use crate::model::{UnloadPolicy, UnloadReason, shares};

use super::*;

impl State {
    /// Sets when idle tabs unload, and unloads any already due.
    pub(crate) fn set_unload_policy(&mut self, policy: UnloadPolicy) {
        tracing::info!(after = ?policy.after, "idle tab unloading");
        self.idle.set_policy(policy);
        self.unload_idle_tabs();
    }

    /// Unloads every tab that has been off screen past the policy's time. Returns
    /// how many unloaded.
    pub(crate) fn unload_idle_tabs(&mut self) -> usize {
        let views = &self.tab_views;
        let now = Instant::now();
        let due = self.idle.due(&self.browser, |id| views.contains(id), now);
        let (content, pip) = (&self.content, &self.pip);
        let mut soon = self.idle.due_soon(
            &self.browser,
            |id| views.contains(id),
            |id| pip.in_call(id) || content.must_stay_live(id),
            now,
        );
        soon.retain(|id| !due.contains(id));
        // `TANDEM_RESIDENT_APPS`: tabs on the most used sites freeze instead.
        let due = self.freeze_resident(due);
        let soon = self.freeze_resident(soon);
        let unloaded = self.unload(due, UnloadReason::Idle, |tab| {
            tracing::info!(%tab, "idle tab unloaded");
        });
        unloaded
            + self.unload(soon, UnloadReason::Idle, |tab| {
                tracing::info!(%tab, "quiet tab unloaded soon");
            })
    }

    /// Under memory pressure: unloads up to `count` hidden tabs, those whose pages
    /// hold the most memory first. `sizes` is each process's footprint in bytes, by
    /// process ID. Returns how many unloaded.
    pub(crate) fn unload_largest_tabs(&mut self, sizes: &HashMap<i32, u64>, count: usize) -> usize {
        let renderers: HashMap<_, _> = self
            .browser
            .tabs()
            .filter(|t| self.tab_views.contains(t.id))
            .filter_map(|t| Some((t.id, self.content.tab_renderer(t.id)?)))
            .collect();
        let bytes = shares(&renderers, sizes);
        let views = &self.tab_views;
        let picked = self.idle.largest(
            &self.browser,
            |id| views.contains(id),
            &bytes,
            Instant::now(),
            count,
        );
        self.unload(picked, UnloadReason::Pressure, |tab| {
            let mb = bytes.get(&tab).map_or(0, |b| b >> 20);
            tracing::info!(target: "tandem::perf", what = "memory pressure", %tab, mb, "tab unloaded under memory pressure");
        })
    }

    /// Unloads `tab` now for `reason`, as if it were due, or freezes it as idle
    /// unloading would. False if it cannot unload, such as the tab on screen. The
    /// instant benchmark uses it.
    pub(super) fn unload_now(&mut self, tab: TabId, reason: UnloadReason) -> bool {
        let loaded = self.tab_views.contains(tab);
        if loaded && reason == UnloadReason::Idle && self.freeze_resident(vec![tab]).is_empty() {
            return true;
        }
        loaded
            && self.unload(
                vec![tab],
                reason,
                |tab| tracing::info!(%tab, "tab unloaded now"),
            ) == 1
    }

    /// Unloads `tabs` for `reason`, except the one mounted, a split's other half and
    /// a tab in picture in picture. Calls `log` for each. Returns how many unloaded.
    fn unload(&mut self, tabs: Vec<TabId>, reason: UnloadReason, log: impl Fn(TabId)) -> usize {
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        let mut unloaded = 0;
        for tab in tabs {
            if Some(tab) == mounted || self.is_split_mate(tab) || self.pip_tab() == Some(tab) {
                continue;
            }
            self.tab_views.release(tab);
            self.idle.forget(tab);
            self.row_spinners.rested(tab);
            self.content.tab_unloaded(tab, reason);
            unloaded += 1;
            log(tab);
        }
        if unloaded > 0 {
            self.check_pages();
        }
        unloaded
    }
}
