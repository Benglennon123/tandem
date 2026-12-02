//! Tailors, browser side: the set the app gave, and handing it to renderers.

use std::sync::{LazyLock, Mutex, PoisonError};

use cef::*;
use tandem_core::tailor::TailorSet;

use super::{EXTRA_KEY, SET_MESSAGE, SKIP_MESSAGE};
use crate::browsers;
use crate::embed::post_to_ui;

/// Whether the app turned tailors on, by giving the engine a set.
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the app turned tailors on.
pub(crate) fn enabled() -> bool {
    ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The set to apply. Any thread may read it.
static CURRENT: LazyLock<Mutex<TailorSet>> = LazyLock::new(Mutex::default);

fn current() -> TailorSet {
    CURRENT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Whether there is anything a renderer needs to hear: tailors, sites off, or a change
/// since launch that may have taken some away.
fn worth_sending(set: &TailorSet) -> bool {
    !set.tailors.is_empty() || !set.off.is_empty() || set.generation > 1
}

/// Applies `set` from now on, and sends it to every live page at once. Any thread may
/// call it. Pages made from now on carry it from the start.
pub fn set(set: TailorSet) {
    ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    let tailors = set.tailors.len();
    let generation = set.generation;
    {
        let mut current = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);
        if set.generation < current.generation {
            return;
        }
        *current = set;
    }
    tracing::debug!(tailors, generation, "tailor set changed");
    // Before CEF runs there are no pages, and new ones read the set at creation.
    let _ = post_to_ui(|| {
        let set = current();
        for browser in browsers::all() {
            send(&browser, &set);
        }
    });
}

/// Puts the set in a new browser's extra info, making the dictionary if need be.
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>) {
    let set = current();
    if !worth_sending(&set) {
        return;
    }
    let Ok(json) = serde_json::to_string(&set) else {
        return;
    };
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_string(
            Some(&CefString::from(EXTRA_KEY)),
            Some(&CefString::from(json.as_str())),
        );
    }
}

/// Sends the set again as a main frame starts a new document, in case its renderer
/// holds an older one, or made no V8 context at the start.
pub(crate) fn on_load_start(browser: &Browser) {
    let set = current();
    if worth_sending(&set) {
        send(browser, &set);
    }
}

/// Reloads `browser`'s page without tailors. The next page it loads has them again.
pub(crate) fn reload_without(browser: &Browser) {
    if let Some(frame) = browser.main_frame()
        && let Some(mut message) = process_message_create(Some(&CefString::from(SKIP_MESSAGE)))
    {
        frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
    }
    browser.reload();
}

/// Shows `css` on `browser`'s page alone, for the human to see a tailor before they
/// approve it, or takes it off with `None`. A preview never runs a tailor's JS.
pub(crate) fn preview_css(browser: &Browser, css: Option<&str>) {
    use super::script::{self, PREVIEW_KEY};
    let Some(frame) = browser.main_frame() else {
        return;
    };
    let source = match css {
        Some(css) => script::style(PREVIEW_KEY, css),
        None => script::clear(PREVIEW_KEY),
    };
    frame.execute_java_script(Some(&CefString::from(source.as_str())), None, 0);
}

fn send(browser: &Browser, set: &TailorSet) {
    let Some(frame) = browser.main_frame() else {
        return;
    };
    let Ok(json) = serde_json::to_string(set) else {
        return;
    };
    let Some(mut message) = process_message_create(Some(&CefString::from(SET_MESSAGE))) else {
        return;
    };
    if let Some(list) = message.argument_list() {
        list.set_string(0, Some(&CefString::from(json.as_str())));
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}
