//! The passkey switch and Chromium's questions in live tabs. UI thread only.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use cef::*;

use super::{Asking, Gate, wire};
use crate::embed::{BrowserHandle, LiveBrowser, devtools};

/// The patch that asks before a request starts, as the framework's stamp names it.
const PATCH: &str = "-passkeys-only-where-the-human-asks.patch";

/// Read once. Without the patch the messages would only open a DevTools session.
static PATCHED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    let patched = crate::cef_patches::has(PATCH);
    tracing::info!(patched, "chromium passkeys ask first");
    patched
});

thread_local! {
    /// The app's rule. Without one every request is refused.
    static GATE: RefCell<Option<Rc<Gate>>> = const { RefCell::new(None) };
    /// The observer in each tab and popup passkeys are on in, by browser ID.
    static ON: RefCell<HashMap<i32, Registration>> = RefCell::new(HashMap::new());
}

/// Sets the rule for which pages may start a passkey request. Call once, before the
/// first tab opens.
pub fn install(gate: Gate) {
    GATE.with(|g| *g.borrow_mut() = Some(Rc::new(gate)));
}

/// A tab arrived. Passkeys go on if it is the human's, and stay off in a tab an agent
/// opened until the agent gives it to the human.
pub(crate) fn arrived(live: &LiveBrowser, owned: bool) {
    if !owned {
        turn_on(&live.browser);
    }
}

/// A sign-in popup arrived. It is always the human's: an agent's opens as a tab.
pub(crate) fn popup_arrived(browser: &Browser) {
    turn_on(browser);
}

/// Turns passkeys off while an agent holds the tab, or on again when it goes to the
/// human. Off ends a request the tab has. Call after each change of owner. The owner is
/// read on the UI thread, so a hand back that races another agent's take never leaves
/// them on. Safe from any thread.
pub(crate) fn follow_owner(browser: &BrowserHandle) {
    let handle = browser.clone();
    browser.run_on_ui(move |live: &LiveBrowser| {
        if handle.is_owned() {
            turn_off(&live.browser);
        } else {
            turn_on(&live.browser);
        }
    });
}

/// Forgets a closed browser.
pub(crate) fn forget(id: i32) {
    ON.with(|on| on.borrow_mut().remove(&id));
}

fn turn_on(browser: &Browser) {
    let Some(host) = browser.host().filter(|_| *PATCHED) else {
        return;
    };
    let id = browser.identifier();
    if !ON.with(|on| on.borrow().contains_key(&id)) {
        let mut observer = PasskeyObserver::new();
        let Some(registration) = host.add_dev_tools_message_observer(Some(&mut observer)) else {
            return;
        };
        ON.with(|on| on.borrow_mut().insert(id, registration));
    }
    send(&host, &wire::set(devtools::next_call_id(), true));
    tracing::debug!(browser = id, "passkeys on in tab");
}

fn turn_off(browser: &Browser) {
    let Some(host) = browser.host().filter(|_| *PATCHED) else {
        return;
    };
    // The observer goes first, so none of the agent's DevTools traffic is read.
    let registration = ON.with(|on| on.borrow_mut().remove(&browser.identifier()));
    drop(registration);
    send(&host, &wire::set(devtools::next_call_id(), false));
}

fn send(host: &BrowserHost, message: &[u8]) {
    host.send_dev_tools_message(Some(message));
}

/// Answers Chromium's question. Chromium reads the answer as soon as this returns, so it
/// is sent from here and never later.
fn on_message(browser: &Browser, message: &[u8]) {
    let Some(request) = wire::asked(message) else {
        return;
    };
    let id = browser.identifier();
    // A page loading ahead is dropped, as when it asks for anything else.
    let allow = !crate::ahead::refuse(id, crate::ahead::Holdback::Passkey) && {
        let gate = GATE.with(|g| g.borrow().clone());
        gate.is_some_and(|gate| {
            gate(&Asking {
                browser: id,
                popup: crate::popup::window_state(browser),
            })
        })
    };
    tracing::info!(browser = id, allow, "passkey request");
    if let Some(host) = browser.host() {
        send(
            &host,
            &wire::answer(devtools::next_call_id(), request, allow),
        );
    }
}

wrap_dev_tools_message_observer! {
    struct PasskeyObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(
            &self,
            browser: Option<&mut Browser>,
            message: Option<&[u8]>,
        ) -> ::std::os::raw::c_int {
            if let (Some(browser), Some(message)) = (browser, message) {
                on_message(browser, message);
            }
            // Handled: CEF need not parse it for this observer's other methods.
            1
        }
    }
}
