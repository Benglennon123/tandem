//! Links loaded ahead, renderer side: flagged browsers get the script in each
//! new main frame context, before the page's scripts run.

use std::cell::RefCell;
use std::collections::HashMap;

use cef::*;

use super::{EXTRA_KEY, INTENT_KEY, SLOW_KEY, Trigger, script};

thread_local! {
    /// Flagged browsers in this renderer, with their trigger.
    static FLAGGED: RefCell<HashMap<i32, Trigger>> = RefCell::new(HashMap::new());
}

/// Remembers whether the browser process flagged this browser.
pub(crate) fn on_browser_created(browser: Option<&Browser>, extra: Option<&DictionaryValue>) {
    let key = CefString::from(EXTRA_KEY);
    let Some(extra) = extra.filter(|e| e.has_key(Some(&key)) != 0) else {
        return;
    };
    if let Some(browser) = browser {
        let trigger = Trigger {
            hover_ms: extra.int(Some(&key)),
            intent: extra.bool(Some(&CefString::from(INTENT_KEY))) != 0,
            slow_only: extra.bool(Some(&CefString::from(SLOW_KEY))) != 0,
        };
        FLAGGED.with(|f| f.borrow_mut().insert(browser.identifier(), trigger));
    }
}

/// Forgets a closed browser.
pub(crate) fn on_browser_destroyed(browser: Option<&Browser>) {
    if let Some(browser) = browser {
        FLAGGED.with(|f| f.borrow_mut().remove(&browser.identifier()));
    }
}

/// Runs the script in a flagged browser's new main frame context.
pub(crate) fn on_context_created(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    context: Option<&V8Context>,
) {
    let trigger = browser.and_then(|b| FLAGGED.with(|f| f.borrow().get(&b.identifier()).copied()));
    let main = frame.is_some_and(|f| f.is_main() != 0);
    let (Some(trigger), true, Some(context)) = (trigger, main, context) else {
        return;
    };
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(script(trigger).as_str())),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
}
