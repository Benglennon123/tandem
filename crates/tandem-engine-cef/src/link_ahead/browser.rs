//! Links loaded ahead, browser side: tells a tab's renderer when an agent takes
//! it and gives it back, and again on each new document, which may be in a
//! renderer that has not heard. UI thread only.

use std::cell::RefCell;
use std::collections::HashSet;

use cef::*;

use super::HELD_MESSAGE;
use crate::embed::{BrowserHandle, LiveBrowser};

thread_local! {
    /// Browsers an agent holds.
    static HELD: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
}

/// Turns link ahead off in `browser` while an agent holds it, or on again.
pub(crate) fn hold(browser: &BrowserHandle, held: bool) {
    browser.run_on_ui(move |live: &LiveBrowser| {
        let id = live.browser.identifier();
        HELD.with(|h| {
            if held {
                h.borrow_mut().insert(id);
            } else {
                h.borrow_mut().remove(&id);
            }
        });
        send(&live.browser, held);
    });
}

/// Tells the renderer of a new document in a held browser that it is held.
pub(crate) fn on_load_start(browser: &Browser) {
    let id = browser.identifier();
    if HELD.with(|h| h.borrow().contains(&id)) {
        send(browser, true);
    }
}

/// Forgets a closed browser.
pub(crate) fn forget(id: i32) {
    HELD.with(|h| h.borrow_mut().remove(&id));
}

fn send(browser: &Browser, held: bool) {
    let Some(frame) = browser.main_frame() else {
        return;
    };
    let Some(mut message) = process_message_create(Some(&CefString::from(HELD_MESSAGE))) else {
        return;
    };
    if let Some(args) = message.argument_list() {
        args.set_bool(0, i32::from(held));
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}
