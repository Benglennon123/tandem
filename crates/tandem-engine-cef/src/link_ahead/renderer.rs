//! Links loaded ahead, renderer side: flagged browsers get the script in each
//! new main frame context of a page that allows it, before the page's scripts
//! run, with a native function for the browser side route,
//! `prerender::SPECULATION_MESSAGE`, and for asking whether a link may be
//! prerendered. The script's switch is kept here, out of the page's reach, and
//! turned off while an agent holds the tab. A tab can hold two scripts at once,
//! its page's and a prerendered page's, and both are switched.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use cef::*;

use super::prerender;
use super::{
    ANSWER_MESSAGE, ASK_MESSAGE, EXTRA_KEY, HELD_MESSAGE, NATIVE, ROUTES_MESSAGE, rules, script,
};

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
    /// Each flagged browser's live main frame scripts.
    static LIVE: RefCell<HashMap<i32, Vec<Live>>> = RefCell::new(HashMap::new());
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
        return;
    }
    give_native(context);
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(script().as_str())),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
    let Some(switch) = retval.filter(|v| v.is_function() != 0) else {
        return;
    };
    let live = Live {
        context: context.clone(),
        switch,
    };
    if HELD.with(|h| h.borrow().contains(&id)) {
        call(&live, &[v8_value_create_bool(0)]);
    }
    LIVE.with(|l| l.borrow_mut().entry(id).or_default().push(live));
}

/// Whether an agent holds browser `id`, as the browser process last said.
/// Every human tab hears it, flagged for link ahead or not.
pub(crate) fn held(id: i32) -> bool {
    HELD.with(|h| h.borrow().contains(&id))
}

/// Forgets a script whose context went away.
pub(crate) fn on_context_released(browser: Option<&Browser>, context: Option<&V8Context>) {
    let (Some(browser), Some(context)) = (browser, context) else {
        return;
    };
    LIVE.with(|l| {
        if let Some(scripts) = l.borrow_mut().get_mut(&browser.identifier()) {
            scripts.retain(|s| s.context.is_same(Some(&mut context.clone())) == 0);
        }
    });
}

/// Turns the scripts off while an agent holds the tab, and on again after, or
/// hands them the answer to whether a link may be prerendered. Returns true if
/// the message was this module's.
pub(crate) fn on_process_message(
    browser: Option<&Browser>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    let name = CefString::from(&message.name()).to_string();
    if name != HELD_MESSAGE && name != ANSWER_MESSAGE {
        return false;
    }
    let (Some(browser), Some(args)) = (browser, message.argument_list()) else {
        return true;
    };
    let id = browser.identifier();
    let values = if name == HELD_MESSAGE {
        let held = args.bool(0) != 0;
        HELD.with(|h| {
            let mut h = h.borrow_mut();
            if held {
                h.insert(id);
            } else {
                h.remove(&id);
            }
        });
        vec![v8_value_create_bool(i32::from(!held))]
    } else {
        let href = CefString::from(&args.string(0));
        vec![
            v8_value_create_bool(1),
            v8_value_create_string(Some(&href)),
            v8_value_create_bool(args.bool(1)),
            v8_value_create_bool(args.bool(2)),
        ]
    };
    LIVE.with(|l| {
        for live in l.borrow().get(&id).into_iter().flatten() {
            call(live, &values);
        }
    });
    true
}

/// Calls the script's switch in its own context.
fn call(live: &Live, args: &[Option<V8Value>]) {
    if live.context.is_valid() == 0 || live.context.enter() == 0 {
        return;
    }
    live.switch.execute_function(None, Some(args));
    live.context.exit();
}

/// Gives the script its native function, which it takes and deletes first.
fn give_native(context: &V8Context) {
    let Some(global) = context.global() else {
        return;
    };
    let name = CefString::from(NATIVE);
    let mut handler = SpeculationV8Handler::new();
    let mut function = v8_value_create_function(Some(&name), Some(&mut handler));
    global.set_value_bykey(
        Some(&name),
        function.as_mut(),
        V8Propertyattribute::default(),
    );
}

wrap_v8_handler! {
    struct SpeculationV8Handler;

    impl V8Handler {
        // `native(href, prerender)` asks the browser process to load `href`
        // ahead, or to drop what it holds when `href` is empty.
        // `native(href, false, true)` asks whether `href` may be prerendered.
        // `native(page, false, false, true)` says the page routed a link itself.
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let Some(frame) = v8_context_get_current_context().and_then(|c| c.frame()) else {
                return 1;
            };
            let args = arguments.unwrap_or_default();
            let href = args
                .first()
                .and_then(Option::as_ref)
                .filter(|v| v.is_string() != 0)
                .map(|v| CefString::from(&v.string_value()).to_string());
            let deeper = args
                .get(1)
                .and_then(Option::as_ref)
                .is_some_and(|v| v.is_bool() != 0 && v.bool_value() != 0);
            let ask = args
                .get(2)
                .and_then(Option::as_ref)
                .is_some_and(|v| v.is_bool() != 0 && v.bool_value() != 0);
            let routes = args
                .get(3)
                .and_then(Option::as_ref)
                .is_some_and(|v| v.is_bool() != 0 && v.bool_value() != 0);
            let Some(href) = href else {
                return 1;
            };
            let name = CefString::from(if routes {
                ROUTES_MESSAGE
            } else if ask {
                ASK_MESSAGE
            } else {
                prerender::SPECULATION_MESSAGE
            });
            let Some(mut message) = process_message_create(Some(&name)) else {
                return 1;
            };
            if let Some(list) = message.argument_list() {
                list.set_string(0, Some(&CefString::from(href.as_str())));
                list.set_bool(1, i32::from(deeper));
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}
