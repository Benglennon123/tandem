//! Every live browser, and quitting.
//!
//! CEF objects such as `Browser` are not `Send`. They live only on the CEF UI thread, in
//! [`BROWSERS`], so quitting can reach every one of them. Work from other threads is
//! posted to the UI thread as CEF tasks.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use cef::*;

use crate::quit::{Quit, QuitHook, millis};

thread_local! {
    /// Every live browser, keyed by CEF browser ID. Touched only on the CEF UI thread.
    static BROWSERS: RefCell<HashMap<i32, Browser>> = RefCell::new(HashMap::new());
    /// Browsers Chrome made on its own, keyed by CEF browser ID. Only quitting reaches
    /// them. See [`crate::stray`]. Touched only on the CEF UI thread.
    static STRAYS: RefCell<HashMap<i32, Browser>> = RefCell::new(HashMap::new());
    /// The app's quit, once it starts. Touched only on the CEF UI thread.
    static QUIT: RefCell<Quit> = RefCell::default();
}

/// True between `cef_initialize` and the end of the message loop.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Marks the runtime as accepting work, or not.
pub(crate) fn set_running(running: bool) {
    RUNNING.store(running, Ordering::SeqCst);
}

/// Tracks a browser, so [`close_all_browsers`] reaches it.
pub(crate) fn register_browser(browser: Browser) {
    crate::screen_reader::arrived(&browser);
    #[cfg(target_os = "macos")]
    crate::embed::host_view::opened(&browser);
    BROWSERS.with(|b| b.borrow_mut().insert(browser.identifier(), browser));
}

/// One live browser, any of them. Call on the UI thread.
pub(crate) fn any_browser() -> Option<Browser> {
    BROWSERS.with(|b| b.borrow().values().next().cloned())
}

/// The live browser with this ID. Call on the UI thread.
pub(crate) fn by_id(id: i32) -> Option<Browser> {
    BROWSERS.with(|b| b.borrow().get(&id).cloned())
}

/// Every live browser. Call on the UI thread.
pub(crate) fn all() -> Vec<Browser> {
    BROWSERS.with(|b| b.borrow().values().cloned().collect())
}

/// Forgets a browser. Ends the message loop if it was the last and `quit_if_empty`.
pub(crate) fn unregister_browser(id: i32, quit_if_empty: bool) {
    #[cfg(target_os = "macos")]
    crate::embed::host_view::closed(id);
    let empty = BROWSERS.with(|b| {
        let mut b = b.borrow_mut();
        b.remove(&id);
        b.is_empty()
    });
    if empty && quit_if_empty {
        tracing::info!(elapsed_ms = quit_elapsed_ms(), "every browser closed");
        quit_message_loop();
    }
}

/// Tracks a browser Chrome made on its own, so quitting closes it. One that arrives
/// after quitting started missed the close, so it closes now. Call on the UI thread.
pub(crate) fn register_stray(browser: Browser) {
    if quit_elapsed_ms().is_some() {
        close(&browser);
    }
    STRAYS.with(|s| s.borrow_mut().insert(browser.identifier(), browser));
}

/// Forgets a browser Chrome made on its own. Call on the UI thread.
pub(crate) fn unregister_stray(id: i32) {
    STRAYS.with(|s| s.borrow_mut().remove(&id));
}

/// Asks `browser` to close, with no "Leave site?" prompt: the windows are already
/// off screen, so it could never be answered.
fn close(browser: &Browser) {
    #[cfg(target_os = "macos")]
    crate::embed::host_view::closing(browser.identifier());
    if let Some(host) = browser.host() {
        host.close_browser(1);
    }
}

/// Adds work to run on the UI thread the moment quitting starts, before any browser
/// is asked to close. See [`crate::quit`].
pub(crate) fn add_quit_hook(hook: QuitHook) {
    QUIT.with(|q| q.borrow_mut().add(hook));
}

/// Milliseconds since quitting started, or `None` if it has not.
pub(crate) fn quit_elapsed_ms() -> Option<u64> {
    QUIT.with(|q| q.borrow().elapsed(Instant::now()).map(millis))
}

/// Starts quitting: runs the quit hooks, then asks every browser to close. The message
/// loop quits after the last one goes. Only the first call does anything, so the last
/// window closing during the quit does not start it again. Runs on the UI thread.
pub(crate) fn close_all_browsers() {
    // Take the hooks out first: a hook that closes windows calls back in here.
    let Some(hooks) = QUIT.with(|q| q.borrow_mut().start(Instant::now())) else {
        return;
    };
    tracing::info!("quitting");
    #[cfg(target_os = "macos")]
    crate::embed::set_quitting();
    for hook in hooks {
        hook();
    }
    tracing::info!(elapsed_ms = quit_elapsed_ms(), "quit hooks done");
    // CEF ends the message loop only once Chrome's own windows are gone too.
    let strays: Vec<Browser> = STRAYS.with(|s| s.borrow().values().cloned().collect());
    if !strays.is_empty() {
        tracing::info!(browsers = strays.len(), "closing browsers outside tandem");
    }
    for stray in &strays {
        close(stray);
    }
    let browsers: Vec<Browser> = BROWSERS.with(|b| b.borrow().values().cloned().collect());
    if browsers.is_empty() {
        quit_message_loop();
        return;
    }
    tracing::info!(browsers = browsers.len(), "closing browsers");
    for browser in &browsers {
        close(browser);
    }
    // A page can still hold the quit: a view that never reports closed. Quit anyway
    // after a short wait. The windows are gone by now, so the wait is not seen.
    post_delayed_task(
        ThreadId::UI,
        Some(&mut QuitDeadlineTask::new()),
        QUIT_GRACE_MS,
    );
}

/// How long quitting waits for pages to report closed before it ends the loop anyway.
const QUIT_GRACE_MS: i64 = 1000;

/// Posts [`close_all_browsers`] to the UI thread. Safe from any thread.
pub(crate) fn request_close_all() {
    if RUNNING.load(Ordering::SeqCst) {
        post_task(ThreadId::UI, Some(&mut CloseAllTask::new()));
    }
}

wrap_task! {
    struct QuitDeadlineTask;

    impl Task {
        fn execute(&self) {
            if RUNNING.load(Ordering::SeqCst) {
                let left = BROWSERS.with(|b| b.borrow().len());
                tracing::warn!(
                    left,
                    elapsed_ms = quit_elapsed_ms(),
                    "pages did not close in time. quitting anyway"
                );
                quit_message_loop();
            }
        }
    }
}

wrap_task! {
    struct CloseAllTask;

    impl Task {
        fn execute(&self) {
            close_all_browsers();
        }
    }
}
