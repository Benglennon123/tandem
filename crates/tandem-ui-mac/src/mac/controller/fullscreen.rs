//! HTML fullscreen: a page asked to fill the screen, as YouTube's fullscreen button does.
//!
//! The tab's view leaves the page sheet and covers the whole window, above the
//! sidebar and toolbar, and the window enters native fullscreen. When the page
//! leaves fullscreen the view goes back on its sheet, and the window leaves native
//! fullscreen if we put it there. If you leave native fullscreen yourself, or switch
//! tabs, the page is told to leave fullscreen too.

use objc2_app_kit::{NSAutoresizingMaskOptions, NSWindowStyleMask};
use tandem_core::TabId;

use super::State;

/// A tab showing fullscreen, and whether we put the window in native fullscreen for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Fullscreen {
    tab: TabId,
    entered_native: bool,
}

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
            self.leave_fullscreen(true);
        }
    }

    /// The window left native fullscreen. If a page was still fullscreen, you
    /// left it from the window, so the page has to follow.
    pub(super) fn window_left_fullscreen(&mut self) {
        if let Some(f) = self.fullscreen {
            self.content.exit_fullscreen(f.tab);
            // The window is already out. Do not toggle it again.
            self.leave_fullscreen(false);
        }
    }

    /// Ends fullscreen when its tab is no longer the one showing. Called from render.
    pub(super) fn sync_fullscreen(&mut self) {
        let Some(f) = self.fullscreen else { return };
        if self.browser.active_tab().map(|t| t.id) != Some(f.tab) {
            self.content.exit_fullscreen(f.tab);
            self.leave_fullscreen(true);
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
        let window = &self.ui.window;
        let native = window.styleMask().contains(NSWindowStyleMask::FullScreen);
        // Cover the whole window, above the sidebar, toolbar and sheet.
        view.removeFromSuperview();
        view.setFrame(self.ui.root.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        self.ui.root.addSubview(&view);
        if !native {
            window.toggleFullScreen(None);
        }
        self.fullscreen = Some(Fullscreen {
            tab,
            entered_native: !native,
        });
        self.content.tab_shown(tab);
        tracing::info!(%tab, "page entered fullscreen");
    }

    /// Puts the tab's view back on its sheet. Leaves native fullscreen if we
    /// entered it and `leave_native` is set.
    fn leave_fullscreen(&mut self, leave_native: bool) {
        let Some(f) = self.fullscreen.take() else {
            return;
        };
        if let Some((id, view)) = &self.ui.mounted
            && *id == f.tab
        {
            view.removeFromSuperview();
            view.setFrame(self.ui.clip.bounds());
            self.ui.clip.addSubview(view);
            self.content.tab_shown(f.tab);
        }
        let window = &self.ui.window;
        if leave_native
            && f.entered_native
            && window.styleMask().contains(NSWindowStyleMask::FullScreen)
        {
            window.toggleFullScreen(None);
        }
        tracing::info!(tab = %f.tab, "page left fullscreen");
    }
}
