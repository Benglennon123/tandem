//! Links loaded ahead, renderer side: flagged browsers get the script in each
//! new main frame context of a page that allows it, before the page's scripts
//! run. The script's switch is kept here, out of the page's reach, and turned
//! off while an agent holds the tab. A prerendering script also gets a native
//! function for the browser side route, `prerender::SPECULATION_MESSAGE`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use cef::*;

use super::prerender::{self, Mode};
use super::{EXTRA_KEY, HELD_MESSAGE, NATIVE, rules, script};

/// A page's script, by the switch it evaluated to.
struct Live {
    context: V8Context,
    switch: V8Value,
}

thread_local! {
    /// Flagged browsers in this renderer.
    static FLAGGED: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
    /// Flagged browsers that prerender, by when.
    static PRERENDER: RefCell<HashMap<i32, Mode>> = RefCell::new(HashMap::new());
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
        let key = CefString::from(prerender::EXTRA_KEY);
        let ms = extra
            .filter(|e| e.has_key(Some(&key)) != 0)
            .and_then(|e| u32::try_from(e.int(Some(&key))).ok());
        if let Some(ms) = ms {
            PRERENDER.with(|p| {
                p.borrow_mut()
                    .insert(browser.identifier(), Mode::from_script_ms(ms))
            });
        }
    }
}

/// Forgets a closed browser.
pub(crate) fn on_browser_destroyed(browser: Option<&Browser>) {
    if let Some(browser) = browser {
        let id = browser.identifier();
        FLAGGED.with(|f| f.borrow_mut().remove(&id));
        PRERENDER.with(|p| p.borrow_mut().remove(&id));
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
    let mode = PRERENDER.with(|p| p.borrow().get(&id).copied());
    if mode.is_some() {
        give_native(context);
    }
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(script(mode).as_str())),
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
            let Some(href) = href else {
                return 1;
            };
            let name = CefString::from(prerender::SPECULATION_MESSAGE);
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
