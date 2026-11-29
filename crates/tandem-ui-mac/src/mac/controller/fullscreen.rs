//! HTML fullscreen: a page asked to fill the screen, as YouTube's fullscreen button does.
//!
//! The tab's view leaves the page sheet and covers the whole window, above the
//! sidebar and toolbar, the window's toolbar hides, and the window enters native
//! fullscreen. When the page leaves fullscreen the view goes back on its sheet,
//! and the window leaves native fullscreen if we put it there. If you leave native
//! fullscreen yourself, or switch tabs, the page is told to leave fullscreen too.
//! The rules live in [`crate::model::fullscreen`].

use objc2_app_kit::NSAutoresizingMaskOptions;
use tandem_core::TabId;

use super::State;
use crate::model::fullscreen::{LeaveReason, PageFullscreen, toolbar_visible};

impl State {
    /// The tab whose page fills the window in HTML fullscreen.
    pub(super) fn fullscreen_tab(&self) -> Option<TabId> {
        self.fullscreen.map(|f| f.tab)
    }

    /// The page in `tab` entered or left HTML fullscreen.
    pub(crate) fn set_tab_fullscreen(&mut self, tab: TabId, on: bool) {
        if on {
            self.enter_fullscreen(tab);
        } else if self.fullscreen.is_some_and(|f| f.tab == tab) {
            self.leave_fullscreen(LeaveReason::Page);
        }
    }

    /// The window left native fullscreen. If a page was still fullscreen, you
    /// left it from the window, so the page has to follow.
    pub(super) fn window_left_fullscreen(&mut self) {
        self.leave_fullscreen(LeaveReason::WindowLeft);
    }

    /// Ends fullscreen when its tab is no longer the one showing. Called from render.
    pub(super) fn sync_fullscreen(&mut self) {
        let Some(f) = self.fullscreen else { return };
        if self.browser.active_tab().map(|t| t.id) != Some(f.tab) {
            self.leave_fullscreen(LeaveReason::TabHidden);
        }
    }

    fn enter_fullscreen(&mut self, tab: TabId) {
        if self.fullscreen.is_some() {
            return;
        }
        let Some(view) = self
            .ui
            .mounted
            .as_ref()
            .filter(|(id, _)| *id == tab)
            .map(|(_, v)| v.clone())
        else {
            // Only the showing tab may go fullscreen. Tell a hidden one to stop.
            self.content.exit_fullscreen(tab);
            return;
        };
        let f = PageFullscreen::enter(tab, self.window_fullscreen());
        // Cover the whole window, above the sidebar, toolbar and sheet.
        view.removeFromSuperview();
        view.setFrame(self.ui.root.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        self.ui.root.addSubview(&view);
        self.fullscreen = Some(f);
        self.sync_toolbar_visible();
        if f.enters_native() {
            self.ui.window.toggleFullScreen(None);
        }
        // Gives the page focus back, so its keys and Esc reach it.
        self.content.tab_shown(tab);
        tracing::info!(%tab, "page entered fullscreen");
    }

    /// Puts the tab's view back on its sheet, the toolbar back, and the window
    /// out of native fullscreen if we put it there.
    fn leave_fullscreen(&mut self, why: LeaveReason) {
        let Some(f) = self.fullscreen.take() else {
            return;
        };
        if PageFullscreen::tells_page(why) {
            self.content.exit_fullscreen(f.tab);
        }
        if let Some((id, view)) = &self.ui.mounted
            && *id == f.tab
        {
            view.removeFromSuperview();
            view.setFrame(self.ui.clip.bounds());
            self.ui.clip.addSubview(view);
            self.content.tab_shown(f.tab);
        }
        self.sync_toolbar_visible();
        if f.leaves_native(why, self.window_fullscreen()) {
            self.ui.window.toggleFullScreen(None);
        }
        tracing::info!(tab = %f.tab, ?why, "page left fullscreen");
    }

    /// Hides the window's toolbar while a page is fullscreen. In native
    /// fullscreen a visible toolbar stays pinned above the page as a gray bar.
    fn sync_toolbar_visible(&self) {
        if let Some(toolbar) = self.ui.window.toolbar() {
            toolbar.setVisible(toolbar_visible(self.fullscreen.as_ref()));
        }
    }
}
