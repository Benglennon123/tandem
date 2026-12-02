//! Tailors, renderer side.
//!
//! Each renderer process keeps the newest [`TailorSet`] it was given: in a browser's
//! extra info when the browser came to this process, or in a `tandem.tailors` message
//! when the set changed. When a main frame's V8 context is made, before the page's
//! scripts run, the tailors that match its URL go in. A message for a page already
//! showing puts the new set on it late, which only changes what changed.

use std::cell::RefCell;
use std::collections::HashSet;

use cef::*;
use tandem_core::tailor::TailorSet;

use super::script::{self, PAGE_KEY};
use super::{EXTRA_KEY, SET_MESSAGE, SKIP_MESSAGE};

thread_local! {
    /// The newest set this process has seen.
    static SET: RefCell<TailorSet> = RefCell::default();
    /// Browsers whose next page loads without tailors.
    static SKIP_NEXT: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
    /// Browsers whose page now shows without tailors.
    static SKIPPED: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
}

/// Keeps `set` if it is newer than what this process has.
fn keep(set: TailorSet) {
    SET.with(|s| {
        let mut s = s.borrow_mut();
        if set.generation >= s.generation {
            *s = set;
        }
    });
}

/// Reads the set from a new browser's extra info.
pub(crate) fn on_browser_created(extra: Option<&DictionaryValue>) {
    let key = CefString::from(EXTRA_KEY);
    let Some(extra) = extra.filter(|e| e.has_key(Some(&key)) != 0) else {
        return;
    };
    let json = CefString::from(&extra.string(Some(&key))).to_string();
    match serde_json::from_str::<TailorSet>(&json) {
        Ok(set) => keep(set),
        Err(error) => tracing::warn!(%error, "tailors in extra info do not parse"),
    }
}

/// Forgets a closed browser.
pub(crate) fn on_browser_destroyed(browser: Option<&Browser>) {
    if let Some(browser) = browser {
        let id = browser.identifier();
        SKIP_NEXT.with(|s| s.borrow_mut().remove(&id));
        SKIPPED.with(|s| s.borrow_mut().remove(&id));
    }
}

/// Puts the matching tailors on a main frame's new context.
pub(crate) fn on_context_created(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    context: Option<&V8Context>,
) {
    let (Some(browser), Some(frame), Some(context)) = (browser, frame, context) else {
        return;
    };
    if frame.is_main() == 0 {
        return;
    }
    let id = browser.identifier();
    let skip = SKIP_NEXT.with(|s| s.borrow_mut().remove(&id));
    SKIPPED.with(|s| {
        let mut s = s.borrow_mut();
        if skip {
            s.insert(id);
        } else {
            s.remove(&id);
        }
    });
    if skip {
        return;
    }
    let url = CefString::from(&frame.url()).to_string();
    let snippets = SET.with(|s| {
        let set = s.borrow();
        script::for_page(PAGE_KEY, &set.matching(&url), false)
    });
    for snippet in snippets {
        let (mut retval, mut exception) = (None, None);
        context.eval(
            Some(&CefString::from(snippet.as_str())),
            None,
            0,
            Some(&mut retval),
            Some(&mut exception),
        );
    }
}

/// Handles a set or a skip from the browser process. Returns true if it was one.
pub(crate) fn on_process_message(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    let name = CefString::from(&message.name()).to_string();
    if name == SKIP_MESSAGE {
        if let Some(browser) = browser {
            SKIP_NEXT.with(|s| s.borrow_mut().insert(browser.identifier()));
        }
        return true;
    }
    if name != SET_MESSAGE {
        return false;
    }
    let Some(args) = message.argument_list() else {
        return true;
    };
    let json = CefString::from(&args.string(0)).to_string();
    let set = match serde_json::from_str::<TailorSet>(&json) {
        Ok(set) => set,
        Err(error) => {
            tracing::warn!(%error, "a tailor set does not parse");
            return true;
        }
    };
    keep(set);
    let (Some(browser), Some(frame)) = (browser, frame) else {
        return true;
    };
    let skipped = SKIPPED.with(|s| s.borrow().contains(&browser.identifier()));
    if frame.is_main() == 0 || skipped {
        return true;
    }
    let url = CefString::from(&frame.url()).to_string();
    let snippets = SET.with(|s| {
        let set = s.borrow();
        script::for_page(PAGE_KEY, &set.matching(&url), true)
    });
    for snippet in snippets {
        frame.execute_java_script(Some(&CefString::from(snippet.as_str())), None, 0);
    }
    true
}
