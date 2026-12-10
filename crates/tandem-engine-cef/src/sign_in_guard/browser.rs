//! The sign-in guard, browser side: decides whether a focused sign-in field calls for
//! loading a scripted page again, and holds input back until it has. UI thread only.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use cef::*;
use serde_json::json;

use super::{FOCUSED_MESSAGE, LOOK_MESSAGE, SCRIPTED_MESSAGE};
use crate::browsers;
use crate::embed::{BrowserHandle, LiveBrowser, devtools};
use crate::prompts::OwnerSlot;

thread_local! {
    /// Browsers loading again, each with the browsers whose input waits for it.
    static LOADING: RefCell<HashMap<i32, HashSet<i32>>> = RefCell::new(HashMap::new());
}

/// An agent's script is about to run in the page `browser` shows.
pub(crate) fn scripted(browser: &BrowserHandle) {
    browser.run_on_ui(|live: &LiveBrowser| send(&live.browser, SCRIPTED_MESSAGE));
}

/// The human got the tab. Its sign-in field may have focus already.
pub(crate) fn look(browser: &BrowserHandle) {
    browser.run_on_ui(|live: &LiveBrowser| send(&live.browser, LOOK_MESSAGE));
}

/// Loads the page `browser` shows again, with its input held back until then.
pub(crate) fn load_again(browser: &BrowserHandle) {
    browser.run_on_ui(|live: &LiveBrowser| start(&live.browser, live.id()));
}

/// Whether the guard is loading this browser's page again. Such a load is never put to
/// the human or an agent: staying would leave the script where the human types.
pub(crate) fn is_loading(id: i32) -> bool {
    LOADING.with(|l| l.borrow().contains_key(&id))
}

fn send(browser: &Browser, name: &str) {
    if let (Some(frame), Some(mut message)) = (
        browser.main_frame(),
        process_message_create(Some(&CefString::from(name))),
    ) {
        frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
    }
}

/// Hears that a sign-in field took focus. `owner` is the agent that holds the focused
/// page, if one does. Returns true if the message was this module's.
pub(crate) fn on_process_message(
    browser: Option<&Browser>,
    owner: &OwnerSlot,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != FOCUSED_MESSAGE {
        return false;
    }
    let (Some(browser), Some(args)) = (browser, message.argument_list()) else {
        return true;
    };
    // An agent filling in a sign-in itself is left alone.
    if crate::prompts::owner_of(owner).is_some_and(|o| !o.hold.human_drives()) {
        return true;
    }
    let focused = browser.identifier();
    let first = first_opener(focused);
    for index in 0..args.size() {
        let scripted = args.int(index);
        if scripted != focused && first_opener(scripted) != first {
            continue;
        }
        if let Some(page) = browsers::by_id(scripted) {
            tracing::info!(
                browser = scripted,
                focused,
                "sign-in field in use. loading the agent's page again"
            );
            start(&page, focused);
        }
    }
    true
}

/// The browser that opened `id`, and so on up to the first.
fn first_opener(id: i32) -> i32 {
    let mut at = id;
    while let Some(opener) = browsers::by_id(at)
        .and_then(|b| b.host())
        .map(|h| h.opener_identifier())
        .filter(|opener| *opener != 0)
    {
        at = opener;
    }
    at
}

/// Loads `page` again and ignores input to `typing` until the new document is there.
fn start(page: &Browser, typing: i32) {
    let id = page.identifier();
    ignore_input(typing, true);
    let running = LOADING.with(|l| {
        let mut loading = l.borrow_mut();
        let running = loading.contains_key(&id);
        loading.entry(id).or_default().insert(typing);
        running
    });
    if running {
        return;
    }
    // A page that answered a form is asked for by address, so the form is not sent again.
    let posted = page
        .host()
        .and_then(|h| h.visible_navigation_entry())
        .is_some_and(|e| e.has_post_data() != 0);
    match page.main_frame() {
        Some(frame) if posted => {
            let url = CefString::from(&frame.url()).to_string();
            let plain = url.split('#').next().unwrap_or_default();
            frame.load_url(Some(&CefString::from(plain)));
        }
        _ => page.reload(),
    }
}

fn ignore_input(id: i32, ignore: bool) {
    if let Some(host) = browsers::by_id(id).and_then(|b| b.host()) {
        devtools::send_once(
            &host,
            "Input.setIgnoreInputEvents",
            json!({ "ignore": ignore }),
        );
    }
}

/// Lets input through again to the browsers that waited for `id` and for no other.
fn done(id: i32) -> bool {
    let free: Option<Vec<i32>> = LOADING.with(|l| {
        let mut loading = l.borrow_mut();
        let waited = loading.remove(&id)?;
        Some(
            waited
                .into_iter()
                .filter(|w| !loading.values().any(|others| others.contains(w)))
                .collect(),
        )
    });
    let was_loading = free.is_some();
    for browser in free.into_iter().flatten() {
        ignore_input(browser, false);
    }
    was_loading
}

/// A new document is in place. Its page has no script of the agent's.
pub(crate) fn committed(id: i32) {
    done(id);
}

/// The browser stopped loading. If no new document came, as when the human stops the
/// load, the old page still has the script. Focus leaves the field, so using it again
/// starts over.
pub(crate) fn stopped(browser: &Browser) {
    let id = browser.identifier();
    let waited: Vec<i32> = LOADING.with(|l| {
        l.borrow()
            .get(&id)
            .map(|w| w.iter().copied().collect())
            .unwrap_or_default()
    });
    for frame in waited
        .into_iter()
        .filter_map(browsers::by_id)
        .filter_map(|b| b.focused_frame())
    {
        let blur = CefString::from("document.activeElement?.blur()");
        frame.execute_java_script(Some(&blur), None, 0);
    }
    if done(id) {
        tracing::warn!(browser = id, "the agent's page did not load again");
    }
}

/// Forgets a closed browser. One that closed runs no script any more.
pub(crate) fn forget(id: i32) {
    done(id);
}
