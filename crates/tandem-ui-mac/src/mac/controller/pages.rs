//! Closing tabs and letting go of their page views.
//!
//! [`crate::model::pages`] owns the views and counts them. This tells the content
//! source, which closes the browser, and checks after every close that no page
//! view outlived its tab. See docs/performance.md.

use super::*;

impl State {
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
        self.pip_forget(tab);
        self.idle.forget(tab);
        self.content.tab_closed(tab);
        if self.hover == Some(SidebarHit::Close(tab)) {
            self.hover = None;
        }
    }

    /// Open tabs and the page views held, for the leak check.
    pub(crate) fn page_counts(&self) -> crate::model::PageCounts {
        self.tab_views.counts(&self.browser, &self.outside_tabs())
    }

    /// Tabs whose page shows outside the sidebar: the Glance's and quick windows'.
    fn outside_tabs(&self) -> Vec<TabId> {
        let glance = self.glance.glances.current().map(|g| g.tab.id);
        self.quick.tabs().chain(glance).collect()
    }

    /// Warns if a page view outlives its tab. Strays are let go, so one bug does not
    /// keep a browser alive for the rest of the session.
    pub(super) fn check_pages(&mut self) {
        for tab in self.tab_views.check(&self.browser, &self.outside_tabs()) {
            self.tab_views.release(tab);
            self.tab_views.release_glance(tab);
            self.pip_forget(tab);
            self.tab_views.release_quick(tab);
            self.content.tab_closed(tab);
        }
    }
}
