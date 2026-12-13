//! Page transitions, renderer side: flagged browsers get the script in each
//! new main frame context of a web page, before the page's scripts run. Not
//! while an agent holds the tab: a transition takes every click for its
//! length, an agent's too, and needs both pages to opt in, so a page made
//! while held is never moved into.

use std::cell::RefCell;
use std::collections::HashSet;

use cef::*;

use super::{EXTRA_KEY, page_allows, script};

thread_local! {
    /// Browsers in this renderer whose pages move between each other.
    static ENABLED: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
}

/// Remembers whether the browser process flagged this browser.
pub(crate) fn on_browser_created(browser: Option<&Browser>, extra: Option<&DictionaryValue>) {
    let key = CefString::from(EXTRA_KEY);
    let flagged = extra.is_some_and(|e| e.has_key(Some(&key)) != 0 && e.bool(Some(&key)) != 0);
    if let (true, Some(browser)) = (flagged, browser) {
        ENABLED.with(|e| e.borrow_mut().insert(browser.identifier()));
    }
}

/// Forgets a closed browser.
pub(crate) fn on_browser_destroyed(browser: Option<&Browser>) {
    if let Some(browser) = browser {
        ENABLED.with(|e| e.borrow_mut().remove(&browser.identifier()));
    }
}

/// Runs the script in a flagged browser's new main frame context.
pub(crate) fn on_context_created(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    context: Option<&V8Context>,
) {
    let enabled = browser.is_some_and(|b| {
        let id = b.identifier();
        ENABLED.with(|e| e.borrow().contains(&id)) && !crate::link_ahead::renderer::held(id)
    });
    let Some(frame) = frame.filter(|f| enabled && f.is_main() != 0) else {
        return;
    };
    let Some(context) = context else {
        return;
    };
    if !page_allows(&CefString::from(&frame.url()).to_string()) {
        return;
    }
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(script().as_str())),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
}
