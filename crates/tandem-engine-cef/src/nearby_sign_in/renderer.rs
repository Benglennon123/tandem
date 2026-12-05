//! Nearby sign-in, renderer side.
//!
//! Browsers flagged in their extra info get `watch.js` in every frame's new V8
//! context, with one native function it takes and deletes. The function sends the
//! request summary to the browser process.

use std::cell::RefCell;
use std::collections::HashSet;

use cef::*;

use super::{EXTRA_KEY, SCRIPT, START_MESSAGE};

/// Name of the native function. The script deletes it as soon as it reads it.
const NATIVE: &str = "__tandemNearbySignIn";

thread_local! {
    /// Browsers in this renderer that get the script.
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

/// Installs the script in a new context of a flagged browser.
pub(crate) fn on_context_created(browser: Option<&Browser>, context: Option<&V8Context>) {
    let enabled = browser.is_some_and(|b| ENABLED.with(|e| e.borrow().contains(&b.identifier())));
    let Some(context) = context.filter(|_| enabled) else {
        return;
    };
    let Some(global) = context.global() else {
        return;
    };
    let name = CefString::from(NATIVE);
    let mut handler = NearbyV8Handler::new();
    let mut function = v8_value_create_function(Some(&name), Some(&mut handler));
    global.set_value_bykey(
        Some(&name),
        function.as_mut(),
        V8Propertyattribute::default(),
    );
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(SCRIPT)),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
}

fn send(frame: &Frame, json: &str) {
    let Some(mut message) = process_message_create(Some(&CefString::from(START_MESSAGE))) else {
        return;
    };
    if let Some(list) = message.argument_list() {
        list.set_string(0, Some(&CefString::from(json)));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
}

wrap_v8_handler! {
    struct NearbyV8Handler;

    impl V8Handler {
        // `native(json)` reports one request.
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
            let json = arguments
                .unwrap_or_default()
                .first()
                .and_then(Option::as_ref)
                .filter(|v| v.is_string() != 0)
                .map(|v| CefString::from(&v.string_value()).to_string());
            if let Some(json) = json {
                send(&frame, &json);
            }
            1
        }
    }
}
