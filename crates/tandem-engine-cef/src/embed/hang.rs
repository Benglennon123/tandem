//! The hang watch, browser side: is each visible page's renderer still answering?
//!
//! Every [`TICK`] each visible page gets a ping, which `renderer_ping` answers from
//! the page's main thread. A page silent past [`crate::hang_watch::BUDGET`] reports
//! [`PageEvent::Unresponsive`], and its next answer [`PageEvent::Responsive`]. Both
//! log under `tandem::perf` as `what=hang`.
//!
//! Chromium's own hang monitor, which only notices after input goes unanswered,
//! reports here too. Its callback is kept, because it is the one way to end a hung
//! renderer: see [`end_hung`]. Everything runs on the CEF UI thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Once;
use std::time::Instant;

use super::*;
use crate::hang_watch::{Answer, HangWatch, Step, TICK};
use crate::renderer_ping::{PING_MESSAGE, PONG_MESSAGE};

struct Watched {
    browser: Browser,
    events: PageEvents,
    watch: HangWatch,
    /// Chromium's callback while its hang monitor holds the page as hung.
    chromium: Option<UnresponsiveProcessCallback>,
}

thread_local! {
    static WATCHED: RefCell<HashMap<i32, Watched>> = RefCell::new(HashMap::new());
}

fn with<R>(id: i32, f: impl FnOnce(&mut Watched) -> R) -> Option<R> {
    WATCHED.with(|w| w.borrow_mut().get_mut(&id).map(f))
}

/// Starts watching a new embedded browser. It counts once a page commits and the
/// app says it is on screen.
pub(super) fn track(browser: &Browser, events: PageEvents) {
    static TICKER: Once = Once::new();
    TICKER.call_once(start_ticker);
    let watched = Watched {
        browser: browser.clone(),
        events,
        watch: HangWatch::default(),
        chromium: None,
    };
    WATCHED.with(|w| w.borrow_mut().insert(browser.identifier(), watched));
}

/// Stops watching a closed browser.
pub(super) fn untrack(id: i32) {
    let gone = WATCHED.with(|w| w.borrow_mut().remove(&id));
    drop(gone);
}

/// A document committed in the browser's main frame.
pub(super) fn committed(id: i32) {
    with(id, |w| w.watch.committed());
}

/// The browser's renderer process ended. Any Chromium callback is spent.
pub(super) fn ended(id: i32) {
    with(id, |w| {
        w.watch.ended();
        w.chromium = None;
    });
}

/// The app showed or hid the browser.
pub(super) fn set_visible(id: i32, visible: bool) {
    with(id, |w| w.watch.set_visible(visible));
}

/// Handles a renderer's answer. Returns true if the message was one.
pub(super) fn on_process_message(
    browser: Option<&Browser>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != PONG_MESSAGE {
        return false;
    }
    let (Some(browser), Some(args)) = (browser, message.argument_list()) else {
        return true;
    };
    let id = browser.identifier();
    let seq = args.int(0);
    let recovered = with(id, |w| match w.watch.answer(seq, Instant::now()) {
        Answer::Recovered(after) => Some((w.events.clone(), after)),
        Answer::Stale | Answer::InTime => None,
    })
    .flatten();
    if let Some((events, after)) = recovered {
        let waited_ms = millis(after);
        tracing::info!(target: "tandem::perf", what = "hang", browser = id, waited_ms, "page responds again");
        events(PageEvent::Responsive);
    }
    true
}

/// Chromium's hang monitor found the page hung, after input went unanswered.
/// Keeps its callback. Returns true, so Chromium leaves the decision to us.
pub(super) fn chromium_unresponsive(
    browser: Option<&Browser>,
    callback: Option<&UnresponsiveProcessCallback>,
) -> bool {
    let Some(browser) = browser else {
        return false;
    };
    let id = browser.identifier();
    let newly = with(id, |w| {
        w.chromium = callback.cloned();
        w.watch.mark_hung().then(|| w.events.clone())
    });
    let Some(newly) = newly else {
        return false;
    };
    tracing::warn!(target: "tandem::perf", what = "hang", browser = id, source = "chromium", "page not responding");
    if let Some(events) = newly {
        events(PageEvent::Unresponsive);
    }
    true
}

/// Chromium saw the hung page answer again.
pub(super) fn chromium_responsive(id: i32) {
    let recovered = with(id, |w| {
        w.chromium = None;
        w.watch.mark_responsive().then(|| w.events.clone())
    })
    .flatten();
    if let Some(events) = recovered {
        tracing::info!(target: "tandem::perf", what = "hang", browser = id, source = "chromium", "page responds again");
        events(PageEvent::Responsive);
    }
}

/// Ends a hung page's renderer through Chromium's callback, which reports the
/// process as killed. Returns false when Chromium has not called the page hung,
/// so there is nothing to end it with.
pub(super) fn end_hung(id: i32) -> bool {
    let Some(callback) = with(id, |w| w.chromium.take()).flatten() else {
        return false;
    };
    tracing::info!(browser = id, "ending a hung page");
    callback.terminate();
    true
}

/// The human chose to wait. The page gets another full budget, and Chromium's
/// monitor starts over.
pub(super) fn wait_more(id: i32) {
    let callback = with(id, |w| {
        w.watch.wait_more(Instant::now());
        w.chromium.take()
    })
    .flatten();
    if let Some(callback) = callback {
        callback.wait();
    }
}

/// Pings every visible page, and reports the ones that went silent.
fn tick_all() {
    let now = Instant::now();
    let mut hung = Vec::new();
    WATCHED.with(|w| {
        for (&id, watched) in w.borrow_mut().iter_mut() {
            let held = crate::prompts::has_dialog(id)
                || watched
                    .browser
                    .host()
                    .is_some_and(|h| h.has_dev_tools() != 0);
            match watched.watch.tick(now, held) {
                Step::Idle => {}
                Step::Ping(seq) => ping(&watched.browser, seq),
                Step::Hung(after) => hung.push((id, watched.events.clone(), after)),
            }
        }
    });
    // Outside the borrow: the app's handler may call back in.
    for (id, events, after) in hung {
        let waited_ms = millis(after);
        tracing::warn!(target: "tandem::perf", what = "hang", browser = id, waited_ms, "page not responding");
        events(PageEvent::Unresponsive);
    }
}

fn ping(browser: &Browser, seq: i32) {
    let Some(frame) = browser.main_frame() else {
        return;
    };
    let Some(mut message) = process_message_create(Some(&CefString::from(PING_MESSAGE))) else {
        return;
    };
    if let Some(list) = message.argument_list() {
        list.set_int(0, seq);
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}

/// Posts [`tick_all`] to the UI thread every [`TICK`] while CEF runs.
fn start_ticker() {
    let spawned = std::thread::Builder::new()
        .name("tandem-hang-watch".to_owned())
        .spawn(|| {
            loop {
                std::thread::sleep(TICK);
                if is_quitting() || !post_to_ui(tick_all) {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "hung pages will not be noticed");
    }
}

fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}
