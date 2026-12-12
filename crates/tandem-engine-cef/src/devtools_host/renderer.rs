//! The DevTools host, renderer side: installs `host.js` in the flagged browser's
//! DevTools page as its context is made.

use std::cell::RefCell;
use std::collections::HashSet;

use cef::*;

use super::{EXTRA_KEY, SCRIPT};

/// The only page that gets the host.
const FRONTEND_PREFIX: &str = "devtools://devtools/";

thread_local! {
    /// Browsers in this renderer that are DevTools.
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

/// Installs the host in the DevTools page's main frame.
pub(crate) fn on_context_created(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    context: Option<&V8Context>,
) {
    let enabled = browser.is_some_and(|b| ENABLED.with(|e| e.borrow().contains(&b.identifier())));
    let main = frame.is_some_and(|f| {
        f.is_main() != 0
            && CefString::from(&f.url())
                .to_string()
                .starts_with(FRONTEND_PREFIX)
    });
    let Some(context) = context.filter(|_| enabled && main) else {
        return;
    };
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(SCRIPT)),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
}
