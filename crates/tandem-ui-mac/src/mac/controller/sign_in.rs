//! Where a page that starts a passkey or nearby sign-in sits in this window.
//!
//! The decision is [`crate::model::sign_in_gate`]. This module reads what it needs
//! from the chrome and AppKit: whether the page is the one in front, and whether
//! its window is on screen and key in the active app.

use objc2_app_kit::{NSRunningApplication, NSWindow, NSWindowOcclusionState};
use tandem_core::TabId;

use super::State;

/// What the chrome knows about a page that asks to sign in.
#[derive(Debug)]
pub struct SignInSpot {
    /// The page is loading ahead from the command bar.
    pub loading_ahead: bool,
    /// The page is the one in front of its window.
    pub front: bool,
    /// Its window is visible, not minimized and not fully covered.
    pub window_visible: bool,
    /// Its window is the key window.
    pub window_key: bool,
    /// tandem is the active app.
    pub app_active: bool,
    /// The window a sheet for it opens over.
    pub window: objc2::rc::Retained<NSWindow>,
}

impl State {
    /// Where `tab`'s page sits, for a sign-in it started. `None` if this window
    /// does not hold it.
    pub(crate) fn sign_in_spot(&self, tab: TabId) -> Option<SignInSpot> {
        if !self.has_tab(tab) {
            return None;
        }
        let quick = self.quick_window(tab);
        let front = if quick.is_some() {
            true
        } else if self.glance.glances.is_open() {
            self.holds_glance(tab)
        } else {
            self.browser.active_tab().is_some_and(|t| t.id == tab)
        };
        let window = quick.unwrap_or_else(|| self.window());
        Some(SignInSpot {
            loading_ahead: self.holds_ahead(tab),
            front,
            window_visible: window.isVisible()
                && !window.isMiniaturized()
                && window
                    .occlusionState()
                    .contains(NSWindowOcclusionState::Visible),
            window_key: window.isKeyWindow(),
            app_active: NSRunningApplication::currentApplication().isActive(),
            window,
        })
    }
}
