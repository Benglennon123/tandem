//! Each browser's own `NSView`, and whether the browser is closing.
//!
//! The only place that reads CEF's window handles. A handle is a bare pointer that CEF
//! keeps handing out after the view is freed, so it is read once, as the browser
//! arrives, and held weakly from then on. See [`crate::closing`]. Everything here runs
//! on the CEF UI thread, which on macOS is the main thread.

use std::cell::RefCell;

use cef::*;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::NSView;

use crate::closing::Views;

thread_local! {
    static VIEWS: RefCell<Views<Weak<NSView>>> = RefCell::default();
}

/// Takes note of a new browser's view. Call as it arrives, from `on_after_created`.
pub(crate) fn opened(browser: &Browser) {
    let handle = browser
        .host()
        .map_or(std::ptr::null_mut(), |host| host.window_handle());
    // SAFETY: on macOS CEF's window handle is the browser's `NSView`, or null. CEF made
    // it just before it reported the browser, so it is alive here.
    let view = unsafe { Retained::retain(handle.cast::<NSView>()) };
    let view = view.as_ref().map(Weak::from_retained).unwrap_or_default();
    VIEWS.with(|v| v.borrow_mut().opened(browser.identifier(), view));
}

/// CEF reported the browser closed.
pub(crate) fn closed(browser: i32) {
    VIEWS.with(|v| v.borrow_mut().closed(browser));
}

/// The browser's view, or `None` once it is freed.
pub(crate) fn of(browser: &Browser) -> Option<Retained<NSView>> {
    VIEWS.with(|v| v.borrow().view(browser.identifier(), Weak::load))
}

/// The view of the page that opened `browser`, or `None` if it is gone.
pub(crate) fn of_opener(browser: &Browser) -> Option<Retained<NSView>> {
    // Only compared, never followed: the opener may have closed since.
    let handle = browser.host()?.opener_window_handle().cast::<NSView>();
    VIEWS.with(|v| {
        v.borrow().find(Weak::load, |view| {
            std::ptr::eq(Retained::as_ptr(view), handle)
        })
    })
}

/// Whether the browser is on its way out, so nothing it asks can be answered.
pub(crate) fn is_closing(browser: &Browser) -> bool {
    super::is_quitting() || VIEWS.with(|v| v.borrow().is_closing(browser.identifier(), Weak::load))
}

/// The browser will close whatever its page says. It asks nothing from now on, and what
/// it already asks is declined: an open prompt holds the page's view, and CEF finishes
/// closing only once that is freed.
pub(crate) fn closing(browser: i32) {
    VIEWS.with(|v| v.borrow_mut().close(browser));
    // Later, as this may run from inside the chrome while it drops the tab.
    super::post_to_ui(move || {
        super::jsdialog::page_closing(browser);
        crate::prompts::page_closing(browser);
    });
}
