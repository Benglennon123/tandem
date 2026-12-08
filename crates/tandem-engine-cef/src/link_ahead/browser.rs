//! Links loaded ahead, browser side: tells a tab's renderer when an agent takes
//! it and gives it back, and again on each new document, which may be in a
//! renderer that has not heard. Answers whether a link may be prerendered, and
//! keeps the sites seen routing their own links. UI thread only.

use std::cell::RefCell;
use std::collections::HashSet;

use cef::*;

use super::routes::Routed;
use super::{ANSWER_MESSAGE, ASK_MESSAGE, HELD_MESSAGE, ROUTES_MESSAGE};
use crate::embed::{BrowserHandle, LiveBrowser};

thread_local! {
    /// Browsers an agent holds.
    static HELD: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
    /// Sites seen routing their own links this session.
    static ROUTED: RefCell<Routed> = RefCell::new(Routed::default());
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
        crate::embed::quiet_neighbours::held(id, held);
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

/// Answers a renderer asking whether a link may be prerendered: not when the
/// tab would open it in a new tab, as a pinned tab does, since a click on a
/// prerendered link skips that check, and not on a site that routes its own
/// links. `leaves` is the tab's start page check. Also hears that a page routed
/// a link itself. Returns true if the message was this module's.
pub(crate) fn on_process_message(
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
    leaves: impl FnOnce(&str) -> bool,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    let name = CefString::from(&message.name()).to_string();
    if name != ASK_MESSAGE && name != ROUTES_MESSAGE {
        return false;
    }
    let (Some(frame), Some(args)) = (frame, message.argument_list()) else {
        return true;
    };
    let href = CefString::from(&args.string(0)).to_string();
    if name == ROUTES_MESSAGE {
        tracing::debug!("page routes its own links, loading nothing ahead on its site");
        ROUTED.with(|r| r.borrow_mut().learn(&href));
        return true;
    }
    let routes = ROUTED.with(|r| r.borrow().knows(&href));
    let may = !href.is_empty() && !routes && !leaves(&href);
    let Some(mut answer) = process_message_create(Some(&CefString::from(ANSWER_MESSAGE))) else {
        return true;
    };
    if let Some(list) = answer.argument_list() {
        list.set_string(0, Some(&CefString::from(href.as_str())));
        list.set_bool(1, i32::from(may));
        list.set_bool(2, i32::from(routes));
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut answer));
    true
}
