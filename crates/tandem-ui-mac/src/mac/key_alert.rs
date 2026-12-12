//! The native alert for [`KeyNotice`], shown before any window exists.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, class, msg_send, sel};
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
use objc2_foundation::NSString;

use crate::model::key_notice::{KeyButton, KeyNotice};

/// Builds the alert. [`ask_key_notice`] shows it.
#[must_use]
pub fn key_alert(mtm: MainThreadMarker, notice: &KeyNotice) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(notice.title));
    alert.setInformativeText(&NSString::from_str(&notice.message));
    for &button in notice.buttons {
        let added = alert.addButtonWithTitle(&NSString::from_str(button.title()));
        // AppKit gives the first button Return. Quit takes Escape, and the others no
        // key, so no key can cost anyone their sign-ins.
        if button == KeyButton::Quit {
            added.setKeyEquivalent(&NSString::from_str("\u{1b}"));
        } else if button == KeyButton::NewKey {
            added.setKeyEquivalent(&NSString::from_str(""));
        }
    }
    // The Dock's Quit, a restart and a log out work while it is up.
    alert
        .window()
        .setPreventsApplicationTerminationWhenModal(false);
    alert
}

/// Shows the notice and waits. Returns the button the human chose. Anything else, such
/// as the Dock's Quit, is [`KeyButton::Quit`].
#[must_use]
pub fn ask_key_notice(mtm: MainThreadMarker, notice: &KeyNotice) -> KeyButton {
    let _quit = QuitEvents::heard(mtm);
    let response = key_alert(mtm, notice).runModal();
    usize::try_from(response - NSAlertFirstButtonReturn)
        .ok()
        .and_then(|at| notice.buttons.get(at).copied())
        .unwrap_or(KeyButton::Quit)
}

/// Hears the quit event the Dock, a restart and a log out send. AppKit hears it only
/// once the app has finished launching, which it has not while the alert is up. Stops
/// on drop, so AppKit's own handler takes over.
struct QuitEvents(Retained<AnyObject>);

/// `kCoreEventClass`.
const CORE_EVENT: u32 = u32::from_be_bytes(*b"aevt");
/// `kAEQuitApplication`.
const QUIT_EVENT: u32 = u32::from_be_bytes(*b"quit");

impl QuitEvents {
    /// Sends quit events to the app's `terminate:`, as AppKit does.
    fn heard(mtm: MainThreadMarker) -> Self {
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: the manager is a singleton. It sends `terminate:` the event and a
        // reply. `terminate:` takes any object and ignores the second. The app outlives
        // the handler.
        unsafe {
            let manager: Retained<AnyObject> =
                msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
            let _: () = msg_send![
                &*manager,
                setEventHandler: &*app,
                andSelector: sel!(terminate:),
                forEventClass: CORE_EVENT,
                andEventID: QUIT_EVENT
            ];
            Self(manager)
        }
    }
}

impl Drop for QuitEvents {
    fn drop(&mut self) {
        // SAFETY: takes two four-character codes and returns nothing.
        unsafe {
            let _: () = msg_send![
                &*self.0,
                removeEventHandlerForEventClass: CORE_EVENT,
                andEventID: QUIT_EVENT
            ];
        }
    }
}
