//! The media watcher, renderer side.
//!
//! Browsers flagged in their extra info, with the browser process's marker, get the
//! watcher in every frame's new V8 context, before the page's scripts run. Chromium
//! makes no context for a frame that may not run script, so a sandboxed frame is
//! never asked and logs no refusal.

use std::cell::RefCell;
use std::collections::HashMap;

use cef::*;

use super::{EXTRA_KEY, watcher_script};

thread_local! {
    /// Browsers in this renderer that are watched, with the marker to report with.
    static MARKERS: RefCell<HashMap<i32, String>> = RefCell::new(HashMap::new());
}

/// Remembers the marker if the browser process flagged this browser.
pub(crate) fn on_browser_created(browser: Option<&Browser>, extra: Option<&DictionaryValue>) {
    let key = CefString::from(EXTRA_KEY);
    let marker = extra
        .filter(|e| e.has_key(Some(&key)) != 0)
        .map(|e| CefString::from(&e.string(Some(&key))).to_string())
        .filter(|m| !m.is_empty());
    if let (Some(marker), Some(browser)) = (marker, browser) {
        MARKERS.with(|m| m.borrow_mut().insert(browser.identifier(), marker));
    }
}

/// Forgets a closed browser.
pub(crate) fn on_browser_destroyed(browser: Option<&Browser>) {
    if let Some(browser) = browser {
        MARKERS.with(|m| m.borrow_mut().remove(&browser.identifier()));
    }
}

/// Runs the watcher in a flagged browser's new frame context.
pub(crate) fn on_context_created(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    context: Option<&V8Context>,
) {
    let marker = browser.and_then(|b| MARKERS.with(|m| m.borrow().get(&b.identifier()).cloned()));
    let (Some(marker), Some(frame), Some(context)) = (marker, frame, context) else {
        return;
    };
    let id = CefString::from(&frame.identifier()).to_string();
    let Some(script) = watcher_script(&id, &marker) else {
        return;
    };
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(script.as_str())),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
}
