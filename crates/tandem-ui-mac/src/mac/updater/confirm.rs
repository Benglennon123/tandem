//! The alert that asks before tandem restarts into a staged update. The shelf
//! button, the app menu and Settings all restart through it, so a click never
//! closes tandem without saying so first. What it says comes from
//! [`crate::model::update`].

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSModalResponse};
use objc2_foundation::NSString;

use crate::model::update;

/// Asks whether to restart into `version` now, and calls `restart` on yes.
///
/// A sheet on the key window when there is one, so page events keep reaching the
/// chrome. With no window open, such as from the menu, an app modal alert.
pub(super) fn confirm_restart(mtm: MainThreadMarker, version: &str, restart: impl Fn() + 'static) {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&update::confirm_title(version)));
    alert.setInformativeText(&NSString::from_str(update::CONFIRM_TEXT));
    alert.addButtonWithTitle(&NSString::from_str(update::RESTART_BUTTON));
    alert.addButtonWithTitle(&NSString::from_str(update::LATER_BUTTON));

    let window = NSApplication::sharedApplication(mtm).keyWindow();
    let Some(window) = window else {
        if alert.runModal() == NSAlertFirstButtonReturn {
            restart();
        }
        return;
    };
    let handler = RcBlock::new(move |response: NSModalResponse| {
        if response == NSAlertFirstButtonReturn {
            restart();
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
}
