//! Browsers embedded in a view the app owns. macOS only.
//!
//! [`crate::page`] gives each page its own CEF top level window. This module instead
//! puts a Chromium browser inside an `NSView` the app supplies, such as a tab's content
//! area in the native chrome. Everything here runs on the CEF UI thread, which on
//! macOS is the main thread. Browsers are made asynchronously: see [`EmbeddedBrowser`].
//!
//! The page reports titles, URLs, favicons, loading state, find results, new window
//! requests, HTML fullscreen, downloads and whether it plays sound through a
//! [`PageEvents`] callback. It is called from inside CEF, so it should queue work with
//! [`post_to_ui`] rather than touch the app's views directly.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use cef::*;
use objc2_app_kit::NSView;

use crate::page;

mod client;
mod display;
mod download;
mod favicon_fetch;
mod find;
mod hang;
mod life_span;
mod load;
mod media;
mod request;

use self::client::*;
use self::display::*;
use self::favicon_fetch::*;
use self::life_span::*;
use self::load::*;
use self::media::*;
use self::request::*;
use crate::browser_slot::{Arrival, Slot};

pub use self::download::cancel_download;

/// What an embedded page tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageEvent {
    /// The page title changed.
    Title(String),
    /// The main frame moved to a new URL.
    Address(String),
    /// The page's favicon, as PNG bytes.
    Favicon(Vec<u8>),
    /// The page asked for a new tab, such as a `target=_blank` link. Script popups
    /// open in their own window instead. See [`crate::popup`].
    OpenTab(String),
    /// The human Shift-clicked a link. The chrome previews it in a Glance over the page.
    Glance(String),
    /// The human asked to search the web for this text, from the context menu.
    Search(String),
    /// A download from this page started, moved on or ended.
    Download(crate::download::DownloadReport),
    /// The page entered or left HTML fullscreen, as a video's fullscreen button does.
    /// The app should make the browser's view fill the screen, or put it back.
    Fullscreen(bool),
    /// The page started or stopped playing sound. Still true while muted.
    Audio(bool),
    /// Loading started or stopped, or history changed.
    Loading {
        /// The page is loading.
        loading: bool,
        /// History has a page to go back to.
        can_go_back: bool,
        /// History has a page to go forward to.
        can_go_forward: bool,
    },
    /// The main frame failed to load. A newer navigation taking over is not a failure.
    LoadFailed {
        /// The URL that failed.
        url: String,
        /// Chromium's net error code, such as -105 for a name that did not resolve.
        /// Certificate errors run from -200 to -299.
        code: i32,
    },
    /// The page's renderer process ended: it crashed, ran out of memory or was
    /// killed. The page is blank until it loads again.
    Crashed {
        /// CEF's `cef_termination_status_t`, such as 3 for out of memory.
        status: i32,
        /// The process's exit code, or the signal that ended it.
        exit_code: i32,
    },
    /// The visible page's renderer stopped answering. It is alive but stuck, such as
    /// in an endless script. See `embed::hang`.
    Unresponsive,
    /// A page that was [`PageEvent::Unresponsive`] answers again.
    Responsive,
    /// A new document committed in the main frame. Chromium's own error page, which
    /// follows a [`PageEvent::LoadFailed`], does not count.
    LoadStarted {
        /// The document's URL.
        url: String,
    },
    /// The link under the pointer changed, from Chromium's status message.
    /// Empty when the pointer left the link.
    LinkHover(String),
    /// Find in page progress, after [`EmbeddedBrowser::find`].
    FindResult {
        /// The 1-based match that is selected now. 0 when nothing is selected.
        active: u32,
        /// How many matches the page has.
        total: u32,
    },
}

/// Receives [`PageEvent`]s. Called on the CEF UI thread.
pub type PageEvents = Arc<dyn Fn(PageEvent) + Send + Sync>;

/// Set once the app starts quitting. Embedded browsers then let CEF close normally.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Marks the app as quitting. Called before every browser is asked to close.
pub(crate) fn set_quitting() {
    QUITTING.store(true, Ordering::SeqCst);
}

/// True once the app has started quitting.
pub(crate) fn is_quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

/// One Chromium browser drawn inside an app view. Closes on drop.
///
/// Creation is asynchronous: the browser arrives a little after
/// [`EmbeddedBrowser::create_in`] returns, so showing a tab never waits for
/// Chromium. Work sent with [`EmbeddedBrowser::with_live`] before then waits and
/// runs on arrival, in order.
///
/// CEF finishes closing, and calls `on_before_close`, only when the view it added
/// to the parent is freed. So the app must also let go of the parent view: take it
/// out of its window and drop every reference to it.
pub struct EmbeddedBrowser {
    slot: Slot<LiveBrowser>,
}

impl std::fmt::Debug for EmbeddedBrowser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedBrowser")
            .field("id", &self.slot.live().map(|b| b.id()))
            .finish()
    }
}

impl EmbeddedBrowser {
    /// Starts a browser filling `parent` that loads `url`. Returns at once.
    ///
    /// `background` is the opaque `0xAARRGGBB` color the page shows until it paints,
    /// and behind a document that sets no color of its own. The app picks it from its
    /// brand tokens. Call on the main thread while CEF runs. Returns `None` if CEF
    /// refuses.
    #[must_use]
    pub fn create(parent: &NSView, url: &str, background: u32, events: PageEvents) -> Option<Self> {
        Self::create_in(parent, url, background, events, None)
    }

    /// Like [`EmbeddedBrowser::create`], in a private context when one is given.
    #[must_use]
    pub fn create_in(
        parent: &NSView,
        url: &str,
        background: u32,
        events: PageEvents,
        private: Option<&crate::private::PrivateContext>,
    ) -> Option<Self> {
        let context = private.map(crate::private::PrivateContext::raw);
        Self::create_with(parent, url, background, events, context)
    }

    /// Like [`EmbeddedBrowser::create`], in a named profile's on-disk context when
    /// one is given. See [`crate::profile`].
    #[must_use]
    pub fn create_in_profile(
        parent: &NSView,
        url: &str,
        background: u32,
        events: PageEvents,
        profile: Option<&crate::profile::ProfileContext>,
    ) -> Option<Self> {
        let context = profile.map(crate::profile::ProfileContext::raw);
        Self::create_with(parent, url, background, events, context)
    }

    /// Starts the browser in `context`, or in the global context for `None`.
    fn create_with(
        parent: &NSView,
        url: &str,
        background: u32,
        events: PageEvents,
        mut context: Option<cef::RequestContext>,
    ) -> Option<Self> {
        let size = parent.bounds().size;
        let bounds = Rect {
            x: 0,
            y: 0,
            width: to_px(size.width),
            height: to_px(size.height),
        };
        let parent_ptr: *const NSView = parent;
        let info = WindowInfo {
            runtime_style: RuntimeStyle::ALLOY,
            ..Default::default()
        }
        .set_as_child(parent_ptr.cast_mut().cast(), &bounds);
        let slot = Slot::default();
        let mut client = EmbedClient::new(events, Arc::default(), Arc::default(), slot.clone());
        // Human tabs may use passkeys, once the app turned them on. See `passkeys`.
        let mut extra = crate::passkeys::extra_info();
        // Popups this page opens inherit these settings, background included.
        let settings = BrowserSettings {
            background_color: background,
            ..Default::default()
        };
        // Chromium makes the browser later on this thread and hands it to
        // `on_after_created`, which fills the slot.
        let started = browser_host_create_browser(
            Some(&info),
            Some(&mut client),
            Some(&CefString::from(url)),
            Some(&settings),
            extra.as_mut(),
            context.as_mut(),
        );
        if started == 0 {
            slot.fail();
            return None;
        }
        tracing::debug!(url, "embedded browser requested");
        Some(Self { slot })
    }

    /// Runs `f` on the browser now if it has arrived, or as soon as it does.
    /// Dropped if the page is dropped first.
    pub fn with_live(&self, f: impl FnOnce(&LiveBrowser) + Send + 'static) {
        self.slot.run(f);
    }

    /// The browser, if it has arrived.
    #[must_use]
    pub fn live(&self) -> Option<LiveBrowser> {
        self.slot.live()
    }

    /// Closes the browser and takes its view out of the parent at once, so a new
    /// browser can fill the same parent. Replaces a page that stopped responding:
    /// once its browser is gone, Chromium ends the stuck renderer.
    pub fn discard(self) {
        if let Some(live) = self.slot.live() {
            live.remove_view();
        }
    }
}

impl Drop for EmbeddedBrowser {
    fn drop(&mut self) {
        // A browser still being made is closed when it arrives.
        if let Some(live) = self.slot.abandon() {
            live.close();
        }
    }
}

/// A browser that has arrived. A cheap handle: cloning it does not make a page,
/// and dropping it does not close one. [`EmbeddedBrowser`] owns the page.
#[derive(Clone)]
pub struct LiveBrowser {
    browser: Browser,
}

impl std::fmt::Debug for LiveBrowser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveBrowser")
            .field("id", &self.browser.identifier())
            .finish()
    }
}

impl LiveBrowser {
    pub(super) fn new(browser: Browser) -> Self {
        Self { browser }
    }

    /// CEF's ID for this browser, as [`crate::prompts::Prompt::browser`] reports it.
    #[must_use]
    pub fn id(&self) -> i32 {
        self.browser.identifier()
    }

    /// Loads a URL in the main frame.
    pub fn load(&self, url: &str) {
        if let Some(frame) = self.browser.main_frame() {
            frame.load_url(Some(&CefString::from(url)));
        }
    }

    /// Goes back in history, if it can.
    pub fn back(&self) {
        if self.browser.can_go_back() != 0 {
            self.browser.go_back();
        }
    }

    /// Goes forward in history, if it can.
    pub fn forward(&self) {
        if self.browser.can_go_forward() != 0 {
            self.browser.go_forward();
        }
    }

    /// Accepts the broken certificate of `url`'s host until the app quits, then
    /// loads `url` again.
    pub fn trust_certificate_and_load(&self, url: &str) {
        if crate::requests::TRUSTED.trust(url) {
            tracing::warn!("certificate exception added for this session");
        }
        self.load(url);
    }

    /// Reloads the page.
    pub fn reload(&self) {
        self.browser.reload();
    }

    /// Ends the renderer of a page that stopped responding. The page then reports
    /// [`PageEvent::Crashed`] as killed, and loads again like any ended page.
    /// Returns false when Chromium has not called the page hung yet, so it cannot be
    /// ended this way.
    #[must_use]
    pub fn end_unresponsive(&self) -> bool {
        hang::end_hung(self.id())
    }

    /// Gives a page that stopped responding more time before it counts as hung again.
    pub fn wait_unresponsive(&self) {
        hang::wait_more(self.id());
    }

    /// Stops loading the page.
    pub fn stop(&self) {
        self.browser.stop_load();
    }

    /// Zoom, print and DevTools for this page. See [`crate::tools`].
    #[must_use]
    pub fn tools(&self) -> crate::tools::PageTools {
        crate::tools::PageTools::new(self.browser.clone())
    }

    /// Tells Chromium the page left the screen, or came back.
    ///
    /// A hidden page stops painting and Chromium throttles its timers and
    /// animations, so a background tab costs little. Say so rather than rely on
    /// Chromium noticing that the view left the window.
    pub fn set_hidden(&self, hidden: bool) {
        if let Some(host) = self.browser.host() {
            host.was_hidden(i32::from(hidden));
        }
        hang::set_visible(self.id(), !hidden);
    }

    /// Makes the browser's view fill the app view it was made in, and follow it as
    /// it resizes.
    ///
    /// Chromium sizes the view from the parent's bounds at the moment it was asked
    /// for. The browser arrives later, after the chrome may have resized the parent,
    /// so without this the page stays at that first size in one corner.
    pub(super) fn fill_parent(&self) {
        let Some(host) = self.browser.host() else {
            return;
        };
        let handle = host.window_handle().cast::<NSView>();
        // SAFETY: on macOS CEF's window handle is the browser's `NSView`, alive while
        // the browser is. Retaining keeps it valid while we use it here.
        let Some(view) = (unsafe { objc2::rc::Retained::retain(handle) }) else {
            return;
        };
        // SAFETY: reads the browser view's superview on the main thread.
        let Some(parent) = (unsafe { view.superview() }) else {
            return;
        };
        view.setFrame(parent.bounds());
        view.setAutoresizingMask(
            objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        host.was_resized();
    }

    /// Takes the browser's view out of the app view it was made in. CEF finishes
    /// closing only once that view is freed.
    fn remove_view(&self) {
        let Some(host) = self.browser.host() else {
            return;
        };
        let handle = host.window_handle().cast::<NSView>();
        // SAFETY: as in `fill_parent`. The view is alive while the browser is, and
        // retaining keeps it valid while we use it here, on the main thread.
        if let Some(view) = unsafe { objc2::rc::Retained::retain(handle) } {
            view.removeFromSuperview();
        }
    }

    /// Gives the page keyboard focus.
    pub fn focus(&self) {
        if let Some(host) = self.browser.host() {
            host.set_focus(1);
        }
    }

    /// Closes the browser without unload prompts. The tab is already gone from the
    /// chrome.
    pub(super) fn close(&self) {
        if let Some(host) = self.browser.host() {
            host.close_browser(1);
        }
    }
}

/// Runs `f` on the CEF UI thread soon, outside whatever is running now.
/// Returns false if CEF is not running.
pub fn post_to_ui(f: impl FnOnce() + Send + 'static) -> bool {
    let job: Box<dyn FnOnce() + Send> = Box::new(f);
    let mut task = UiTask::new(Arc::new(std::sync::Mutex::new(Some(job))));
    post_task(ThreadId::UI, Some(&mut task)) != 0
}

type Job = Box<dyn FnOnce() + Send>;

wrap_task! {
    struct UiTask {
        job: Arc<std::sync::Mutex<Option<Job>>>,
    }

    impl Task {
        fn execute(&self) {
            let job = self
                .job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(job) = job {
                job();
            }
        }
    }
}

/// Points to whole pixels. CEF takes view coordinates as integers.
fn to_px(points: f64) -> i32 {
    // Saturating float to int cast. View sizes are far below i32::MAX.
    #[allow(clippy::cast_possible_truncation)]
    let px = points.round() as i32;
    px.max(1)
}
