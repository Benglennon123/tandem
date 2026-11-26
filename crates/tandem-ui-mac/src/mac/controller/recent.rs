//! Ctrl+Tab in most recently used order: ending the cycle when Control comes up.
//!
//! The menu bar sends Ctrl+Tab and Ctrl+Shift+Tab as commands, which step through
//! the model's cycle. The cycle ends, and the tab it landed on counts as used,
//! when the human lets go of Control. See `model::browser` for the order itself.

use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};

use super::State;

impl State {
    /// A modifier key went up or down anywhere in the app. Ends a running Ctrl+Tab
    /// cycle once Control is no longer held.
    pub(super) fn modifiers_changed(&mut self, event: &NSEvent) {
        if event.r#type() != NSEventType::FlagsChanged || !self.browser.is_cycling() {
            return;
        }
        if event
            .modifierFlags()
            .contains(NSEventModifierFlags::Control)
        {
            return;
        }
        if self.browser.end_cycle() {
            tracing::debug!(
                tab = ?self.browser.active_tab().map(|t| t.id),
                "ctrl+tab cycle ended"
            );
            // The tab is already showing. Only the saved session needs the news.
            self.save_session();
        }
    }
}
