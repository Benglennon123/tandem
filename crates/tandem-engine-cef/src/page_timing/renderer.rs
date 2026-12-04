//! Page responsiveness, renderer side.
//!
//! Browsers flagged in their extra info get `timing.js` in each main frame's new V8
//! context, with one native function it takes and deletes. The function sends the
//! report to the browser process with the frame's site, worked out here so the URL
//! never leaves the renderer.

use std::cell::RefCell;
use std::collections::HashSet;

use cef::*;

use super::{EXTRA_KEY, REPORT_MESSAGE, SCRIPT};
use crate::renderer_sites::site_of;

/// Name of the native function. The script deletes it as soon as it reads it.
const NATIVE: &str = "__tandemPageTiming";

thread_local! {
    /// Browsers in this renderer whose pages are measured.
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

/// Installs the script in a flagged browser's new main frame context.
pub(crate) fn on_context_created(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    context: Option<&V8Context>,
) {
    let enabled = browser.is_some_and(|b| ENABLED.with(|e| e.borrow().contains(&b.identifier())));
    let main = frame.is_some_and(|f| f.is_main() != 0);
    let Some(context) = context.filter(|_| enabled && main) else {
        return;
    };
    let Some(global) = context.global() else {
        return;
    };
    let name = CefString::from(NATIVE);
    let mut handler = TimingV8Handler::new();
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
    let url = CefString::from(&frame.url()).to_string();
    let Some(site) = site_of(&url) else {
        return;
    };
    let Some(mut message) = process_message_create(Some(&CefString::from(REPORT_MESSAGE))) else {
        return;
    };
    if let Some(list) = message.argument_list() {
        list.set_string(0, Some(&CefString::from(site.as_str())));
        list.set_string(1, Some(&CefString::from(json)));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
}

wrap_v8_handler! {
    struct TimingV8Handler;

    impl V8Handler {
        // `native(json)` sends one view's report.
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
