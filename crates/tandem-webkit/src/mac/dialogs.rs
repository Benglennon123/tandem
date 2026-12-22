//! A page's `alert` and `confirm`, as a sheet on its window.

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponse};
use objc2_foundation::{NSString, ns_string};
use objc2_web_kit::{WKFrameInfo, WKWebView};

/// Longest message shown, in characters. A page may not fill the screen.
const LONGEST: usize = 600;

/// Shows the message and calls `done` with whether the human chose OK. A page with no
/// window is answered at once with no.
pub(super) fn show(
    web: &WKWebView,
    message: &NSString,
    frame: &WKFrameInfo,
    cancel: bool,
    done: impl Fn(bool) + 'static,
) {
    let Some(window) = web.window() else {
        return done(false);
    };
    // SAFETY: plain getters, on the main thread.
    let host = unsafe { frame.securityOrigin().host() };
    let alert = NSAlert::new(MainThreadMarker::from(web));
    alert.setMessageText(&NSString::from_str(&format!("{host} says")));
    let text: String = message.to_string().chars().take(LONGEST).collect();
    alert.setInformativeText(&NSString::from_str(&text));
    alert.addButtonWithTitle(ns_string!("OK"));
    if cancel {
        alert.addButtonWithTitle(ns_string!("Cancel"));
    }
    let answered = RcBlock::new(move |response: NSModalResponse| {
        done(response == NSAlertFirstButtonReturn);
    });
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&answered));
}
