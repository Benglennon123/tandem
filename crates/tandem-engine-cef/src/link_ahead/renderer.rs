//! Links loaded ahead, renderer side: flagged browsers get the script in each
//! new main frame context of a page that allows it, before the page's scripts
//! run. The script's switch is kept here, out of the page's reach, and turned
//! off while an agent holds the tab.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use cef::*;

use super::{EXTRA_KEY, HELD_MESSAGE, rules, script};

/// A page's script, by the switch it evaluated to.
struct Live {
    context: V8Context,
    switch: V8Value,
}

thread_local! {
    /// Flagged browsers in this renderer.
    static FLAGGED: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
    /// Browsers an agent holds, as the browser process last said.
    static HELD: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
    /// Each flagged browser's current main frame script.
    static LIVE: RefCell<HashMap<i32, Live>> = RefCell::new(HashMap::new());
}

/// Remembers whether the browser process flagged this browser.
pub(crate) fn on_browser_created(browser: Option<&Browser>, extra: Option<&DictionaryValue>) {
    let key = CefString::from(EXTRA_KEY);
    let flagged = extra.is_some_and(|e| e.has_key(Some(&key)) != 0 && e.bool(Some(&key)) != 0);
    if let (true, Some(browser)) = (flagged, browser) {
        FLAGGED.with(|f| f.borrow_mut().insert(browser.identifier()));
    }
}

/// Forgets a closed browser.
pub(crate) fn on_browser_destroyed(browser: Option<&Browser>) {
    if let Some(browser) = browser {
        let id = browser.identifier();
        FLAGGED.with(|f| f.borrow_mut().remove(&id));
        HELD.with(|h| h.borrow_mut().remove(&id));
        LIVE.with(|l| l.borrow_mut().remove(&id));
    }
}

/// Runs the script in a flagged browser's new main frame context, if the page
/// allows it, and keeps its switch. Off at once if an agent holds the tab.
pub(crate) fn on_context_created(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    context: Option<&V8Context>,
) {
    let Some(id) = browser
        .map(Browser::identifier)
        .filter(|id| FLAGGED.with(|f| f.borrow().contains(id)))
    else {
        return;
    };
    let (Some(frame), Some(context)) = (frame.filter(|f| f.is_main() != 0), context) else {
        return;
    };
    let page = CefString::from(&frame.url()).to_string();
    if !url::Url::parse(&page).is_ok_and(|u| rules::page_allows(&u)) {
        LIVE.with(|l| l.borrow_mut().remove(&id));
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
    let Some(switch) = retval.filter(|v| v.is_function() != 0) else {
        LIVE.with(|l| l.borrow_mut().remove(&id));
        return;
    };
    let live = Live {
        context: context.clone(),
        switch,
    };
    if HELD.with(|h| h.borrow().contains(&id)) {
        flip(&live, false);
    }
    LIVE.with(|l| l.borrow_mut().insert(id, live));
}

/// Forgets a script whose context went away.
pub(crate) fn on_context_released(browser: Option<&Browser>, context: Option<&V8Context>) {
    let (Some(browser), Some(context)) = (browser, context) else {
        return;
    };
    LIVE.with(|l| {
        let mut live = l.borrow_mut();
        let id = browser.identifier();
        if live
            .get(&id)
            .is_some_and(|s| s.context.is_same(Some(&mut context.clone())) != 0)
        {
            live.remove(&id);
        }
    });
}

/// Turns the script off while an agent holds the tab, and on again after.
/// Returns true if the message was this module's.
pub(crate) fn on_process_message(
    browser: Option<&Browser>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != HELD_MESSAGE {
        return false;
    }
    let (Some(browser), Some(args)) = (browser, message.argument_list()) else {
        return true;
    };
    let id = browser.identifier();
    let held = args.bool(0) != 0;
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        if held {
            h.insert(id);
        } else {
            h.remove(&id);
        }
    });
    LIVE.with(|l| {
        if let Some(live) = l.borrow().get(&id) {
            flip(live, !held);
        }
    });
    true
}

/// Calls the script's switch in its own context.
fn flip(live: &Live, on: bool) {
    if live.context.is_valid() == 0 || live.context.enter() == 0 {
        return;
    }
    let arg = v8_value_create_bool(i32::from(on));
    live.switch.execute_function(None, Some(&[arg]));
    live.context.exit();
}
