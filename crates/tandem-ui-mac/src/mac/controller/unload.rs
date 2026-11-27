//! Idle tab unloading: tabs off screen too long give their page back.
//!
//! [`crate::model::unload`] picks the tabs. This drops their page views and tells
//! the content source, which closes the browser. The tab keeps its title, favicon
//! and URL in the sidebar. Selecting it asks the source for a new view, which loads
//! the URL again.

use crate::model::UnloadPolicy;

use super::*;

impl State {
    /// Sets when idle tabs unload, and unloads any already due.
    pub(crate) fn set_unload_policy(&mut self, policy: UnloadPolicy) {
        tracing::info!(after = ?policy.after, "idle tab unloading");
        self.idle.set_policy(policy);
        self.unload_idle_tabs();
    }

    /// Unloads every tab that has been off screen past the policy's time.
    pub(crate) fn unload_idle_tabs(&mut self) {
        let views = &self.tab_views;
        let due = self
            .idle
            .due(&self.browser, |id| views.contains_key(&id), Instant::now());
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        for tab in due {
            if Some(tab) == mounted || self.is_split_mate(tab) {
                continue;
            }
            self.tab_views.remove(&tab);
            self.idle.forget(tab);
            self.content.tab_unloaded(tab);
            tracing::info!(%tab, "idle tab unloaded");
        }
    }
}
