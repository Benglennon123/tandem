//! Mounting the active tab's page, closing tabs and letting go of their page views.
//!
//! [`crate::model::pages`] owns the views and counts them. This tells the content
//! source, which closes the browser, and checks after every close that no page
//! view outlived its tab. See docs/performance.md.

use super::*;

impl State {
    /// Shows the active tab's page in the content area, asking for a view if it
    /// has none, and tells the content source which page left and which came.
    pub(super) fn mount_active_tab(&mut self) {
        self.reload_stale_profiles();
        let active = self.browser.active_tab().cloned();
        let want = active.as_ref().map(|t| t.id);
        if self.ui.mounted.as_ref().map(|m| m.0) == want {
            return;
        }
        // A floating window on its way home hands its page back first.
        self.pip_land_now();
        if let Some((old, view)) = self.ui.mounted.take() {
            self.stale.seen(old, Instant::now());
            // A tab that unloaded while the human was away has no page to float.
            let loaded = self.tab_views.contains(old);
            // A video floating in picture in picture keeps its page awake.
            let floats = loaded && (self.pip_keeps(old, &view) || self.pip_on_leave(old, &view));
            if !floats {
                view.removeFromSuperview();
                // Tell the old page it is off screen, so Chromium throttles it.
                self.content.tab_hidden(old);
                if loaded {
                    self.idle.hidden(old, Instant::now());
                }
            }
        }
        // "No tabs yet" only when the space truly has none. A space with tabs but
        // none open, as after the welcome adds Essentials, is a quiet sheet.
        let space_empty =
            self.browser.active_space().is_empty() && self.browser.essentials().is_empty();
        self.ui.empty.setHidden(active.is_some() || !space_empty);
        self.show_private_note(active.is_none() && space_empty);
        let Some(tab) = active else { return };
        let mtm = self.mtm;
        let profile = self.browser.profile_of(tab.id);
        let content = &mut self.content;
        let view = self
            .tab_views
            .view_for(tab.id, || content.view_for_tab(&tab, profile, mtm));
        self.note_view_profile(tab.id);
        self.pip_gives_back(tab.id);
        // A page in the floating window stays there and flies home from it.
        if !self.pip_holds(&view) {
            view.setFrame(self.ui.clip.bounds());
            view.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            self.ui.clip.addSubview(&view);
        }
        self.ui.mounted = Some((tab.id, view));
        self.pip_on_shown(tab.id);
        self.idle.shown(tab.id);
        self.stale.seen(tab.id, Instant::now());
        self.content.tab_shown(tab.id);
        self.tab_ahead_done(tab.id);
        tracing::debug!(tab = %tab.id, title = %tab.display_title(), "tab view mounted");
    }

    /// Closes a tab as the human does. A pinned tab stays and only drops its page.
    pub(super) fn close_tab(&mut self, tab: TabId) {
        if let Some((outcome, _view)) = self.tab_views.close(&mut self.browser, tab) {
            tracing::debug!(%tab, ?outcome, "tab closed by you");
            self.forget_page(tab);
            self.check_pages();
        }
    }

    /// Closes tabs as one batch, so one "Reopen closed tab" brings them all back.
    pub(super) fn close_many(&mut self, tabs: &[TabId]) {
        for (tab, _view) in self.tab_views.close_many(&mut self.browser, tabs) {
            self.forget_page(tab);
        }
        self.check_pages();
    }

    /// Lets go of a tab's page view and tells the content source, after the tab
    /// closed. Showing it again asks for a new view. Call [`State::check_pages`]
    /// once the closing is done.
    pub(super) fn drop_page(&mut self, tab: TabId) {
        self.tab_views.release(tab);
        self.forget_page(tab);
    }

    /// Tells everything else that held on to a closed tab's page.
    fn forget_page(&mut self, tab: TabId) {
        self.tab_ahead_done(tab);
        self.pip_forget(tab);
        self.idle.forget(tab);
        self.row_spinners.forget(tab);
        self.content.tab_closed(tab);
        if self.hover == Some(SidebarHit::Close(tab)) {
            self.hover = None;
        }
    }

    /// What the sidebar holds and how many web panels, for the daily usage summary.
    pub(crate) fn usage_counts(&self) -> (crate::model::browser::UsageCounts, usize) {
        (self.browser.usage_counts(), self.panels.model.items().len())
    }

    /// Open tabs and the page views held, for the leak check.
    pub(crate) fn page_counts(&self) -> crate::model::PageCounts {
        self.tab_views.counts(&self.browser, &self.outside_tabs())
    }

    /// Tabs whose page shows outside the sidebar: the Glance's, quick windows',
    /// web panels' and the page loading ahead.
    fn outside_tabs(&self) -> Vec<TabId> {
        let glance = self.glance.glances.current().map(|g| g.tab.id);
        self.quick
            .tabs()
            .chain(glance)
            .chain(self.panel_tabs())
            .chain(self.ahead.tab())
            .collect()
    }

    /// Warns if a page view outlives its tab. Strays are let go, so one bug does not
    /// keep a browser alive for the rest of the session.
    pub(super) fn check_pages(&mut self) {
        for tab in self.tab_views.check(&self.browser, &self.outside_tabs()) {
            self.tab_views.release(tab);
            self.tab_views.release_glance(tab);
            self.pip_forget(tab);
            self.tab_views.release_quick(tab);
            self.tab_views.release_panel(tab);
            self.tab_views.release_ahead(tab);
            self.content.tab_closed(tab);
        }
    }
}
