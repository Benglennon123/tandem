//! Quitting that looks immediate: every window leaves the screen at once.
//!
//! Chromium takes a while to close its pages and shut down. The human should not
//! watch that, so at the start of quitting the app runs, in order:
//!
//! 1. [`hide_for_quit`]: every window off screen and focus to the next app. Purely
//!    visual, so nothing the human keeps can change.
//! 2. Its own saves, such as the session and history.
//! 3. [`BrowserWindows::close_all_for_quit`]: drops the pages, so Chromium can close
//!    them and shut down out of sight.

use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSWindow};

use super::BrowserWindows;

/// Orders every visible window out and hides the app, so focus moves to the next
/// app at once. Takes a password copied from Settings off the clipboard too, since
/// its timer ends with tandem. Changes nothing else.
pub fn hide_for_quit(app: &NSApplication) {
    let mut hidden = 0_usize;
    for window in app.windows() {
        if window.isVisible() {
            window.orderOut(None);
            hidden += 1;
        }
    }
    app.hide(None);
    super::settings::clear_clipboard();
    tracing::info!(hidden, "windows hidden for quit");
}

impl BrowserWindows {
    /// Closes every browser window. Call at the start of quitting, after the session
    /// is saved.
    ///
    /// Closing a window drops its pages and takes their views out of it, which is
    /// what lets Chromium report them closed. See `EmbeddedBrowser`.
    pub fn close_all_for_quit(&self) {
        let mut windows: Vec<Retained<NSWindow>> = Vec::new();
        self.each(|chrome| windows.extend(chrome.window()));
        // Each close calls back into the coordinator, so no borrow is held here.
        for window in &windows {
            window.close();
        }
        tracing::info!(windows = windows.len(), "windows closed for quit");
    }
}
