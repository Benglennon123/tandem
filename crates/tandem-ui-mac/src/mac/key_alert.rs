//! The native alert for [`KeyNotice`], shown before any window exists.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn};
use objc2_foundation::NSString;

use crate::model::key_notice::{KeyNotice, QUIT};

/// Builds the alert. [`ask_key_notice`] shows it.
#[must_use]
pub fn key_alert(mtm: MainThreadMarker, notice: &KeyNotice) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(notice.title));
    alert.setInformativeText(&NSString::from_str(&notice.message));
    let go_on = alert.addButtonWithTitle(&NSString::from_str(notice.go_on));
    let quit = alert.addButtonWithTitle(&NSString::from_str(QUIT));
    if notice.costs {
        // Return must not cost anyone their sign-ins.
        go_on.setKeyEquivalent(&NSString::from_str(""));
        quit.setKeyEquivalent(&NSString::from_str("\r"));
    } else {
        quit.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    }
    // The Dock's Quit, a restart and a log out work while it is up.
    alert
        .window()
        .setPreventsApplicationTerminationWhenModal(false);
    alert
}

/// Shows the notice and waits. Returns whether the human chose to go on. Anything else,
/// such as the Dock's Quit, is a no.
#[must_use]
pub fn ask_key_notice(mtm: MainThreadMarker, notice: &KeyNotice) -> bool {
    key_alert(mtm, notice).runModal() == NSAlertFirstButtonReturn
}
