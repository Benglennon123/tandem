//! Leaving tandem for another app, and coming back.
//!
//! Leaving floats the tab on screen as leaving its tab does: its video, or its
//! call's window. The tab stays mounted, so its sheet says where the page went.
//! Coming back flies it home. The rules are `left_app` and `back_in_app` in
//! [`crate::model::pip`].

use super::*;

impl State {
    /// Another app came in front. Returns true if something of this window floats.
    pub(crate) fn pip_app_left(&mut self) -> bool {
        // A page still on its way home gets there first, so it can leave again.
        self.pip_land_now();
        if self.pip.model.tab().is_some() {
            return true;
        }
        let Some((tab, view)) = self.ui.mounted.clone() else {
            return false;
        };
        if self.browser.tab(tab).is_none() || !self.tab_views.contains(tab) {
            return false;
        }
        let state = self.pip_state(tab);
        if !self.pip.model.left_app(tab, state) {
            return false;
        }
        self.pip_start(tab, &view);
        self.sync_pip();
        true
    }

    /// tandem is in front again. What floated as you left comes back to its page.
    pub(crate) fn pip_app_returned(&mut self) {
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        if let Some((tab, end)) = mounted.and_then(|t| Some((t, self.pip.model.back_in_app(t)?))) {
            self.pip_finish(tab, end);
        }
    }
}
