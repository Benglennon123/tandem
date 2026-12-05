//! The hang watch, browser side: is each visible page's renderer still answering?
//!
//! Every [`TICK`] each visible page whose window is on screen gets a ping, which
//! `renderer_ping` answers from the page's main thread. While no watched page's
//! window is on screen the watch only looks every [`crate::hang_watch::OFF_SCREEN_TICK`], and with no
//! visible page at all its thread stops, so an idle tandem does not wake for it. A page silent past [`crate::hang_watch::BUDGET`] reports
//! [`PageEvent::Unresponsive`], and its next answer [`PageEvent::Responsive`]. Both
//! log under `tandem::perf` as `what=hang`.
//!
//! Chromium's own hang monitor, which only notices after input goes unanswered,
//! reports here too. Its callback is kept, because it is the one way to end a hung
//! renderer: see [`end_hung`]. Everything runs on the CEF UI thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use objc2_app_kit::{NSView, NSWindowOcclusionState};

use super::*;
use crate::hang_watch::{Answer, HangWatch, Step, TICK, cadence};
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
    wake_if_wanted(id);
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
    wake_if_wanted(id);
}

/// Starts the ticker if the page now wants ticks.
fn wake_if_wanted(id: i32) {
    if with(id, |w| w.watch.wants_ticks()) == Some(true) {
        start_ticker();
    }
}

/// Whether the page's window is at least partly on screen: not minimized, not
/// fully covered, and on an awake display.
fn on_screen(browser: &Browser) -> bool {
    let Some(host) = browser.host() else {
        return false;
    };
    let view = host.window_handle().cast::<NSView>();
    // SAFETY: on macOS CEF's window handle is the browser's `NSView`, alive while
    // the browser is, and this runs on the main thread that owns it.
    let Some(view) = (unsafe { view.as_ref() }) else {
        return false;
    };
    view.window().is_some_and(|window| {
        window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible)
    })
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

/// Pings every visible page on screen, reports the ones that went silent, and
/// sets when the ticker comes next.
fn tick_all() {
    let now = Instant::now();
    let mut hung = Vec::new();
    let (mut watching, mut shown) = (0, 0);
    WATCHED.with(|w| {
        for (&id, watched) in w.borrow_mut().iter_mut() {
            let wants = watched.watch.wants_ticks();
            let visible = wants && on_screen(&watched.browser);
            watching += usize::from(wants);
            shown += usize::from(visible);
            // Off screen, the page is not pinged and its wait does not count.
            let held = !visible
                || crate::prompts::has_dialog(id)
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
    set_cadence(cadence(watching, shown));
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

/// Whether a ticker thread runs.
static TICKING: AtomicBool = AtomicBool::new(false);
/// Which ticker thread is the live one. A thread from before a stop and a start
/// sees a newer number and ends.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The ticker's wait, in milliseconds, which the last tick set.
static NEXT_TICK_MS: AtomicU64 = AtomicU64::new(1000);

/// Records when the ticker comes next, or stops it.
fn set_cadence(next: Option<Duration>) {
    match next {
        Some(wait) => NEXT_TICK_MS.store(millis(wait), Ordering::Relaxed),
        None => TICKING.store(false, Ordering::Relaxed),
    }
}

/// Starts a thread that posts [`tick_all`] to the UI thread, at the cadence the
/// last tick set, until a tick finds nothing to watch. Does nothing if one runs.
/// Runs on the UI thread, as does every tick, so a tick that stops the ticker and
/// a page that starts it again never race.
fn start_ticker() {
    if TICKING.swap(true, Ordering::Relaxed) {
        return;
    }
    NEXT_TICK_MS.store(millis(TICK), Ordering::Relaxed);
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    let spawned = std::thread::Builder::new()
        .name("tandem-hang-watch".to_owned())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(NEXT_TICK_MS.load(Ordering::Relaxed)));
                let live = TICKING.load(Ordering::Relaxed)
                    && GENERATION.load(Ordering::Relaxed) == generation;
                if !live || is_quitting() || !post_to_ui(tick_all) {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        TICKING.store(false, Ordering::Relaxed);
        tracing::warn!(%error, "hung pages will not be noticed");
    }
}

fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}
