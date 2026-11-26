//! Pages: one CEF browser per top level window.
//!
//! CEF objects such as `Browser` are not `Send`. They live only on the CEF UI thread, in
//! [`BROWSERS`]. Async callers hold a [`PageHandle`], which carries the browser ID and
//! a shared, thread safe [`PageShared`]. Work is posted to the UI thread as CEF tasks.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use cef::*;
use tandem_core::EngineKind;
use tandem_engine::EngineError;
use tokio::sync::{oneshot, watch};
use url::Url;

thread_local! {
    /// Every live browser, keyed by CEF browser ID. Touched only on the CEF UI thread.
    static BROWSERS: RefCell<HashMap<i32, Browser>> = RefCell::new(HashMap::new());
}

/// True between `cef_initialize` and the end of the message loop.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Marks the runtime as accepting work, or not.
pub(crate) fn set_running(running: bool) {
    RUNNING.store(running, Ordering::SeqCst);
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

type Waiter = oneshot::Sender<Result<String, String>>;

/// State shared between the UI thread callbacks and the async [`PageHandle`].
#[derive(Debug)]
pub(crate) struct PageShared {
    /// Sends the browser ID once CEF has created the browser.
    created: Mutex<Option<oneshot::Sender<i32>>>,
    /// The browser this page owns. Popups opened from it reuse its client, so they are
    /// told apart by ID.
    browser_id: Mutex<Option<i32>>,
    /// Callers waiting for the current navigation to finish.
    waiters: Mutex<Vec<Waiter>>,
    /// Set once a main frame load has started for the current waiters.
    started: AtomicBool,
    /// Main frame error seen during the current navigation.
    error: Mutex<Option<String>>,
    /// Flips to true when the browser closes.
    closed: watch::Sender<bool>,
    /// The agent driving this page, named on its prompts.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    owner: Arc<Mutex<Option<tandem_engine::PageOwner>>>,
}

impl PageShared {
    fn new(created: oneshot::Sender<i32>) -> Arc<Self> {
        Arc::new(Self {
            created: Mutex::new(Some(created)),
            browser_id: Mutex::new(None),
            waiters: Mutex::new(Vec::new()),
            started: AtomicBool::new(false),
            error: Mutex::new(None),
            closed: watch::channel(false).0,
            owner: Arc::default(),
        })
    }

    fn owns(&self, browser: &Browser) -> bool {
        *lock(&self.browser_id) == Some(browser.identifier())
    }

    fn finish(&self, result: &Result<String, String>) {
        for waiter in lock(&self.waiters).drain(..) {
            let _ = waiter.send(result.clone());
        }
    }
}

/// Async side of one page. Closing happens on drop.
#[derive(Debug)]
pub(crate) struct PageHandle {
    id: i32,
    shared: Arc<PageShared>,
}

fn not_running() -> EngineError {
    EngineError::Unsupported {
        engine: EngineKind::Cef,
        what: "cef runtime not running".to_owned(),
    }
}

fn post(task: &mut Task) -> Result<(), EngineError> {
    if !RUNNING.load(Ordering::SeqCst) || post_task(ThreadId::UI, Some(task)) == 0 {
        return Err(not_running());
    }
    Ok(())
}

/// Opens a window with a blank browser and waits until it exists.
pub(crate) async fn open() -> Result<PageHandle, EngineError> {
    let (tx, rx) = oneshot::channel();
    let shared = PageShared::new(tx);
    post(&mut CreateWindowTask::new(shared.clone()))?;
    let id = rx.await.map_err(|_| EngineError::Closed)?;
    tracing::info!(browser = id, "cef page opened");
    Ok(PageHandle { id, shared })
}

impl PageHandle {
    /// Loads `url` in the main frame. Returns the URL the main frame ended on.
    pub(crate) async fn navigate(&self, url: &Url) -> Result<String, EngineError> {
        if *self.shared.closed.borrow() {
            return Err(EngineError::Closed);
        }
        let (tx, rx) = oneshot::channel();
        post(&mut LoadUrlTask::new(
            self.id,
            self.shared.clone(),
            url.to_string(),
            Arc::new(Mutex::new(Some(tx))),
        ))?;
        match rx.await {
            Ok(Ok(landed)) => Ok(landed),
            Ok(Err(reason)) => Err(EngineError::Navigation {
                url: url.clone(),
                reason,
            }),
            Err(_) => Err(EngineError::Closed),
        }
    }

    /// Sets the agent driving this page.
    pub(crate) fn set_owner(&self, owner: tandem_engine::PageOwner) {
        *lock(&self.shared.owner) = Some(owner);
    }

    /// Resolves once the browser has closed.
    pub(crate) async fn closed(&self) {
        let mut rx = self.shared.closed.subscribe();
        let _ = rx.wait_for(|closed| *closed).await;
    }
}

impl Drop for PageHandle {
    fn drop(&mut self) {
        if !*self.shared.closed.borrow() {
            let _ = post(&mut CloseBrowserTask::new(self.id));
        }
    }
}

/// Tracks a browser created outside this module, so [`close_all_browsers`] reaches it.
pub(crate) fn register_browser(browser: Browser) {
    BROWSERS.with(|b| b.borrow_mut().insert(browser.identifier(), browser));
}

/// Forgets a browser. Ends the message loop if it was the last and `quit_if_empty`.
pub(crate) fn unregister_browser(id: i32, quit_if_empty: bool) {
    let empty = BROWSERS.with(|b| {
        let mut b = b.borrow_mut();
        b.remove(&id);
        b.is_empty()
    });
    if empty && quit_if_empty {
        quit_message_loop();
    }
}

/// Asks every browser to close. The message loop quits after the last one goes.
/// Runs on the UI thread.
pub(crate) fn close_all_browsers() {
    #[cfg(target_os = "macos")]
    crate::embed::set_quitting();
    let browsers: Vec<Browser> = BROWSERS.with(|b| b.borrow().values().cloned().collect());
    if browsers.is_empty() {
        quit_message_loop();
        return;
    }
    for browser in browsers {
        if let Some(host) = browser.host() {
            host.close_browser(0);
        }
    }
    // A page can hold the quit forever: a leave prompt in a tab the human cannot
    // see, or a view that never reports closed. Quit anyway after a short wait.
    if !QUIT_DEADLINE.swap(true, Ordering::SeqCst) {
        post_delayed_task(
            ThreadId::UI,
            Some(&mut QuitDeadlineTask::new()),
            QUIT_GRACE_MS,
        );
    }
}

/// How long quitting waits for pages to report closed before it ends the loop anyway.
const QUIT_GRACE_MS: i64 = 1500;

/// Set once the quit deadline is scheduled, so a second quit does not add another.
static QUIT_DEADLINE: AtomicBool = AtomicBool::new(false);

/// Posts [`close_all_browsers`] to the UI thread. Safe from any thread.
pub(crate) fn request_close_all() {
    let _ = post(&mut CloseAllTask::new());
}

wrap_task! {
    struct CreateWindowTask {
        shared: Arc<PageShared>,
    }

    impl Task {
        fn execute(&self) {
            let mut client = PageClient::new(self.shared.clone());
            let mut view_delegate = crate::page_window::PageBrowserViewDelegate::new();
            let browser_view = browser_view_create(
                Some(&mut client),
                Some(&CefString::from("about:blank")),
                Some(&BrowserSettings::default()),
                None,
                None,
                Some(&mut view_delegate),
            );
            if browser_view.is_none() {
                tracing::error!("cef failed to create a browser view");
                // Dropping the sender wakes the opener with `Closed`.
                lock(&self.shared.created).take();
                return;
            }
            let mut window_delegate = crate::page_window::PageWindowDelegate::new(RefCell::new(browser_view));
            window_create_top_level(Some(&mut window_delegate));
        }
    }
}

wrap_task! {
    struct LoadUrlTask {
        id: i32,
        shared: Arc<PageShared>,
        url: String,
        waiter: Arc<Mutex<Option<Waiter>>>,
    }

    impl Task {
        fn execute(&self) {
            let Some(waiter) = lock(&self.waiter).take() else {
                return;
            };
            let frame = BROWSERS.with(|b| b.borrow().get(&self.id).and_then(Browser::main_frame));
            let Some(frame) = frame else {
                let _ = waiter.send(Err("page closed".to_owned()));
                return;
            };
            // A newer navigation supersedes older ones. Tell their callers.
            self.shared.finish(&Err("superseded by a newer navigation".to_owned()));
            *lock(&self.shared.error) = None;
            self.shared.started.store(false, Ordering::SeqCst);
            lock(&self.shared.waiters).push(waiter);
            tracing::debug!(browser = self.id, url = %self.url, "cef load url");
            frame.load_url(Some(&CefString::from(self.url.as_str())));
        }
    }
}

wrap_task! {
    struct CloseBrowserTask {
        id: i32,
    }

    impl Task {
        fn execute(&self) {
            let browser = BROWSERS.with(|b| b.borrow().get(&self.id).cloned());
            if let Some(host) = browser.and_then(|b| b.host()) {
                host.close_browser(0);
            }
        }
    }
}

wrap_task! {
    struct QuitDeadlineTask;

    impl Task {
        fn execute(&self) {
            if RUNNING.load(Ordering::SeqCst) {
                let left = BROWSERS.with(|b| b.borrow().len());
                tracing::warn!(left, "pages did not close in time. quitting anyway");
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

wrap_client! {
    struct PageClient {
        shared: Arc<PageShared>,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PageDisplayHandler::new(self.shared.clone()))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PageLifeSpanHandler::new(self.shared.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PageLoadHandler::new(self.shared.clone()))
        }

        #[cfg(target_os = "macos")]
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(crate::prompts::dialog_handler(self.shared.owner.clone()))
        }

        #[cfg(target_os = "macos")]
        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(crate::prompts::permission_handler(self.shared.owner.clone()))
        }

        #[cfg(target_os = "macos")]
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            i32::from(crate::prompts::on_process_message(frame.as_deref(), message.as_deref()))
        }
    }
}

wrap_display_handler! {
    struct PageDisplayHandler {
        shared: Arc<PageShared>,
    }

    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let window = browser_view_get_for_browser(browser).and_then(|v| v.window());
            if let Some(window) = window {
                window.set_title(title);
            }
        }
    }
}

wrap_life_span_handler! {
    struct PageLifeSpanHandler {
        shared: Arc<PageShared>,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser.cloned() else {
                return;
            };
            let id = browser.identifier();
            BROWSERS.with(|b| b.borrow_mut().insert(id, browser));
            // The first browser on this client is the page. Later ones are its popups.
            let mut owner = lock(&self.shared.browser_id);
            if owner.is_none() {
                *owner = Some(id);
                if let Some(created) = lock(&self.shared.created).take() {
                    let _ = created.send(id);
                }
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else {
                return;
            };
            let id = browser.identifier();
            if self.shared.owns(browser) {
                self.shared.finish(&Err("page closed".to_owned()));
                self.shared.closed.send_replace(true);
                tracing::info!(browser = id, "cef page closed");
            }
            let empty = BROWSERS.with(|b| {
                let mut b = b.borrow_mut();
                b.remove(&id);
                b.is_empty()
            });
            if empty {
                // Last window gone. End the message loop so the app can shut down.
                quit_message_loop();
            }
        }
    }
}

wrap_load_handler! {
    struct PageLoadHandler {
        shared: Arc<PageShared>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: i32,
            _can_go_back: i32,
            _can_go_forward: i32,
        ) {
            let Some(browser) = browser else {
                return;
            };
            if !self.shared.owns(browser) {
                return;
            }
            if is_loading != 0 {
                self.shared.started.store(true, Ordering::SeqCst);
                return;
            }
            if !self.shared.started.swap(false, Ordering::SeqCst) {
                return;
            }
            let result = match lock(&self.shared.error).take() {
                Some(reason) => Err(reason),
                None => Ok(browser
                    .main_frame()
                    .map(|f| CefString::from(&f.url()).to_string())
                    .unwrap_or_default()),
            };
            self.shared.finish(&result);
        }

        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let (Some(browser), Some(frame)) = (browser, frame) else {
                return;
            };
            if self.shared.owns(browser) && frame.is_main() != 0 {
                self.shared.started.store(true, Ordering::SeqCst);
            }
        }

        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let (Some(browser), Some(frame)) = (browser, frame) else {
                return;
            };
            if !self.shared.owns(browser) || frame.is_main() == 0 {
                return;
            }
            let code = sys::cef_errorcode_t::from(error_code);
            // Aborted loads are usually a newer navigation taking over.
            if code == sys::cef_errorcode_t::ERR_ABORTED {
                return;
            }
            let text = error_text.map(CefString::to_string).unwrap_or_default();
            let url = failed_url.map(CefString::to_string).unwrap_or_default();
            tracing::warn!(url, error = %text, "cef load failed");
            *lock(&self.shared.error) = Some(text);
        }
    }
}
