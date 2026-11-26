//! Passkeys, renderer side.
//!
//! Only browsers created with the passkey flag in their extra info get the shim. The
//! browser process sets that flag on the human's tabs when the app installed a
//! [`super::PasskeyHost`]. Every frame of such a browser gets `shim.js` when its V8
//! context is created, before page scripts run.
//!
//! The shim calls one native function. It sends the request to the browser process and
//! keeps the page's callback until the reply comes back.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use cef::*;

use super::{EXTRA_KEY, REPLY_MESSAGE, REQUEST_MESSAGE};

/// Name of the native function. The shim deletes it as soon as it reads it.
const NATIVE: &str = "__tandemPasskeys";

/// Replaces `navigator.credentials.create` and `get` for `publicKey` requests.
const SHIM: &str = include_str!("shim.js");

/// A page callback waiting for the browser process.
struct Waiting {
    context: V8Context,
    callback: V8Value,
}

thread_local! {
    /// Browsers in this renderer that may use passkeys.
    static ENABLED: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
    /// Requests sent to the browser process, by request ID.
    static PENDING: RefCell<HashMap<u32, Waiting>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

/// Remembers whether the browser process flagged this browser for passkeys.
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

/// Installs the shim in a new context of a flagged browser.
pub(crate) fn on_context_created(browser: Option<&Browser>, context: Option<&V8Context>) {
    let enabled = browser.is_some_and(|b| ENABLED.with(|e| e.borrow().contains(&b.identifier())));
    let Some(context) = context.filter(|_| enabled) else {
        return;
    };
    let Some(global) = context.global() else {
        return;
    };
    let name = CefString::from(NATIVE);
    let mut handler = PasskeyV8Handler::new();
    let mut function = v8_value_create_function(Some(&name), Some(&mut handler));
    global.set_value_bykey(
        Some(&name),
        function.as_mut(),
        V8Propertyattribute::default(),
    );
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(SHIM)),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
}

/// Drops callbacks of a context that went away, such as a frame that navigated.
pub(crate) fn on_context_released(context: Option<&V8Context>) {
    let Some(context) = context else {
        return;
    };
    PENDING.with(|p| {
        p.borrow_mut()
            .retain(|_, w| w.context.is_same(Some(&mut context.clone())) == 0);
    });
}

/// Hands a reply from the browser process to the page. Returns true if it was one.
pub(crate) fn on_process_message(message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != REPLY_MESSAGE {
        return false;
    }
    let Some(args) = message.argument_list() else {
        return true;
    };
    let arg = |i| CefString::from(&args.string(i)).to_string();
    let Ok(id) = arg(0).parse::<u32>() else {
        return true;
    };
    let Some(waiting) = PENDING.with(|p| p.borrow_mut().remove(&id)) else {
        return true;
    };
    if waiting.context.is_valid() == 0 || waiting.context.enter() == 0 {
        return true;
    }
    let ok = v8_value_create_bool(i32::from(arg(1) == "1"));
    let payload = v8_value_create_string(Some(&CefString::from(arg(2).as_str())));
    waiting
        .callback
        .execute_function(None, Some(&[ok, payload]));
    waiting.context.exit();
    true
}

/// Reads a string argument, or an empty string.
fn string_arg(arguments: &[Option<V8Value>], index: usize) -> String {
    arguments
        .get(index)
        .and_then(Option::as_ref)
        .filter(|v| v.is_string() != 0)
        .map(|v| CefString::from(&v.string_value()).to_string())
        .unwrap_or_default()
}

fn send(frame: &Frame, kind: &str, id: &str, json: &str) {
    let Some(mut message) = process_message_create(Some(&CefString::from(REQUEST_MESSAGE))) else {
        return;
    };
    if let Some(list) = message.argument_list() {
        for (index, value) in [kind, id, json].into_iter().enumerate() {
            list.set_string(index, Some(&CefString::from(value)));
        }
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
}

wrap_v8_handler! {
    struct PasskeyV8Handler;

    impl V8Handler {
        // `native(kind, json, callback)` returns the request ID. `native("cancel", id)`
        // cancels one.
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let Some(context) = v8_context_get_current_context() else {
                return 1;
            };
            let Some(frame) = context.frame() else {
                return 1;
            };
            let arguments = arguments.unwrap_or_default();
            let kind = string_arg(arguments, 0);
            if kind == "cancel" {
                send(&frame, &kind, &string_arg(arguments, 1), "");
                return 1;
            }
            let callback = arguments
                .get(2)
                .and_then(Option::clone)
                .filter(|v| v.is_function() != 0);
            let Some(callback) = callback else {
                return 1;
            };
            let id = NEXT.with(|n| {
                let id = n.get();
                n.set(id.wrapping_add(1).max(1));
                id
            });
            PENDING.with(|p| p.borrow_mut().insert(id, Waiting { context, callback }));
            let id = id.to_string();
            send(&frame, &kind, &id, &string_arg(arguments, 1));
            if let Some(retval) = retval {
                *retval = v8_value_create_string(Some(&CefString::from(id.as_str())));
            }
            1
        }
    }
}
