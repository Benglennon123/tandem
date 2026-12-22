//! Browsers embedded in a view the app owns. macOS only.
//!
//! Every tab, the human's and the agents', is a Chromium browser inside an `NSView`
//! the app supplies: the tab's content area in the native chrome. An agent drives its
//! tab through a [`BrowserHandle`], see [`crate::agent`]. Everything here runs on the CEF UI thread, which on
//! macOS is the main thread. Browsers are made asynchronously: see [`EmbeddedBrowser`].
//!
//! The page reports titles, URLs, favicons, loading state, find results, new window
//! requests, HTML fullscreen, picture in picture, downloads and whether it plays sound through a
//! [`PageEvents`] callback. It is called from inside CEF, so it should queue work with
//! [`post_to_ui`] rather than touch the app's views directly.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use cef::*;
use objc2_app_kit::NSView;

use crate::ahead::Holdback;
use crate::browsers;

mod agent_popup;
mod ahead_request;
mod blocking;
mod client;
pub(crate) mod devtools;
mod discard;
mod display;
mod document_pip;
mod download;
mod edge;
mod favicon_fetch;
mod find;
mod frame_check;
mod hang;
mod history_entries;
pub(crate) mod host_view;
pub(crate) mod jsdialog;
mod keyboard;
mod last_frame;
mod license_watch;
mod life_span;
mod live;
mod load;
mod media;
mod no_store;
mod pip;
mod place;
mod process_sites;
pub(crate) mod quiet_neighbours;
mod request;

use self::client::*;
use self::display::*;
use self::favicon_fetch::*;
use self::life_span::*;
use self::load::*;
use self::media::*;
use self::pip::*;
use self::request::*;
use crate::browser_slot::{Arrival, Slot};
use crate::prompts::OwnerSlot;

pub(crate) use self::blocking::{PopupLoads, PopupRequests};
pub(crate) use self::discard::discard_feature;
pub use self::discard::{SetAside, keeps_history};
pub use self::download::cancel_download;
pub(crate) use self::download::started_in;
pub use self::history_entries::{History, HistoryEntry};
pub use self::last_frame::PageFrame;
pub use self::live::{BrowserHandle, LiveBrowser};

/// Asks the app whether a clicked link to this URL leaves the tab's start page.
/// See [`EmbeddedBrowser::keep_start_page`].
pub type StartPage = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// The page's [`StartPage`] question, once the app sets one.
pub(crate) type StartPageSlot = Arc<Mutex<Option<StartPage>>>;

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
    /// The main frame went to a `tandem://` URL, which the app handles itself, such
    /// as the account sign-in redirect. The navigation was cancelled.
    AppLink(String),
    /// The human asked to search the web for this text, from the context menu.
    Search(String),
    /// The human asked for this page's tailors, from the context menu.
    TailorsMenu,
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
    /// The main frame's document first painted something.
    Painted,
    /// The main frame's document reported its load: how it was served and where
    /// the time went. Only a document that started loading on screen reports.
    /// Counts and milliseconds, never a URL. See `page_timing`.
    LoadTimed(tandem_responsiveness::PageLoad),
    /// The main frame started opening a page afresh at this URL: a link, a typed
    /// address or a bookmark. Not history, reloads, form posts or redirects, and
    /// never for a page loaded ahead. Sent before any request goes out.
    Navigating(String),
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
    /// The page's protected media will not play: a license server refused this
    /// browser, or the CDM would not use a key. Sent each time, so the app decides
    /// how often to say so. See [`crate::drm`].
    ProtectedMediaRefused,
    /// A frame started a WebAuthn request that may reach a phone or a security key
    /// nearby, over Bluetooth. Sent each time, but never for a page loading ahead.
    /// See [`crate::nearby_sign_in`].
    NearbySignIn {
        /// The asking frame's committed URL, as the browser process read it.
        frame_url: String,
        /// The main frame's committed URL.
        top_url: String,
    },
    /// The page asked for picture in picture or left it, or the video an automatic
    /// picture in picture would show changed. See [`crate::pip`].
    PictureInPicture(crate::pip::PipReport),
    /// Where the page was scrolled to as its tab was hidden, after
    /// [`LiveBrowser::ask_place`]. None for a page at its top.
    Place(Option<crate::place::Place>),
    /// The color the page shows at a point, `0xRRGGBB`, after
    /// [`LiveBrowser::ask_edge_color`].
    EdgeColor(u32),
    /// A back or forward step finished: shown from the back/forward cache, or
    /// loaded again. See [`crate::history_step`].
    HistoryStep(crate::history_step::HistoryStep),
    /// The password manager wants to save or update the login the human just used.
    /// Answer with [`crate::passwords::answer`]. See [`crate::passwords`].
    PasswordSaveOffered(crate::passwords::SaveOffer),
}

/// Receives [`PageEvent`]s. Most come on the CEF UI thread, and
/// [`PageEvent::ProtectedMediaRefused`] can come on the IO thread, so a receiver
/// must move work to the thread it needs.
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
    owner: OwnerSlot,
    start_page: StartPageSlot,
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
    /// Runs in a private context when one is given.
    #[must_use]
    pub fn create_in(
        parent: &NSView,
        url: &str,
        background: u32,
        events: PageEvents,
        private: Option<&crate::private::PrivateContext>,
    ) -> Option<Self> {
        let context = private.map(crate::private::PrivateContext::raw);
        Self::create_with(parent, url, background, events, context, private.is_some())
    }

    /// Like [`EmbeddedBrowser::create_in`], in a named profile's on-disk context when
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
        Self::create_with(parent, url, background, events, context, false)
    }

    /// Starts the browser in `context`, or in the global context for `None`.
    /// `private` when `context` is a private window's.
    fn create_with(
        parent: &NSView,
        url: &str,
        background: u32,
        events: PageEvents,
        mut context: Option<cef::RequestContext>,
        private: bool,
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
        let owner = OwnerSlot::default();
        let start_page = StartPageSlot::default();
        let mut client = EmbedClient::new(
            events,
            Arc::default(),
            Arc::default(),
            slot.clone(),
            owner.clone(),
            private,
            start_page.clone(),
        );
        // Human tabs may use passkeys, once the app turned them on. See `passkeys`.
        let mut extra = crate::passkeys::extra_info();
        // Every page carries the tailor set from the start. See `tailors`.
        crate::tailors::add_extra_info(&mut extra);
        // The human's pages are timed for responsiveness. See `page_timing`.
        crate::page_timing::add_extra_info(&mut extra);
        // The human's links may load ahead. See `link_ahead`.
        crate::link_ahead::add_extra_info(&mut extra, private);
        // The human's sign-ins may ask macOS for Bluetooth. See `nearby_sign_in`.
        crate::nearby_sign_in::add_extra_info(&mut extra);
        // Every frame gets the media watcher as its script context is made. See `media`.
        crate::media::add_extra_info(&mut extra);
        // The human's pages may move into the next one. See `page_transitions`.
        crate::page_transitions::add_extra_info(&mut extra);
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
        Some(Self {
            slot,
            owner,
            start_page,
        })
    }

    /// Makes this page a start point, as pinned tabs and Essentials are: a link the
    /// human clicks, to a URL `leaves` says leaves the start page, opens in a new tab
    /// through [`PageEvent::OpenTab`] instead. Asked on the main thread at each click.
    pub fn keep_start_page(&self, leaves: StartPage) {
        *self
            .start_page
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(leaves);
    }

    /// A handle any thread may hold, for an agent to drive this page.
    #[must_use]
    pub fn handle(&self) -> BrowserHandle {
        BrowserHandle {
            slot: self.slot.clone(),
            owner: self.owner.clone(),
        }
    }

    /// CEF's ID for the browser, once it has arrived. See [`LiveBrowser::id`].
    #[must_use]
    pub fn id(&self) -> Option<i32> {
        self.slot.live().map(|live| live.id())
    }

    /// The process ID of the renderer that runs this page's main frame, once the
    /// page has loaded. See [`crate::renderer_sites`].
    #[must_use]
    pub fn renderer(&self) -> Option<i32> {
        let id = self.slot.live()?.id();
        crate::renderer_sites::with(|frames| frames.page_process(id))
    }

    /// Whether the page held input the human has not sent, such as a changed form
    /// field, when it last left the screen. `None` when it was not asked since, as
    /// for a page that said `no-store` or one an agent drives.
    #[must_use]
    pub fn holds_input(&self) -> Option<bool> {
        frame_check::holds_input(self.slot.live()?.id())
    }

    /// Runs `f` on the browser now if it has arrived, or as soon as it does.
    /// Dropped if the page is dropped first.
    pub fn with_live(&self, f: impl FnOnce(&LiveBrowser) + Send + 'static) {
        self.slot.run(f);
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

/// Runs `f` on the CEF UI thread soon, outside whatever is running now.
/// Returns false if CEF is not running.
pub fn post_to_ui(f: impl FnOnce() + Send + 'static) -> bool {
    let job: Box<dyn FnOnce() + Send> = Box::new(f);
    let mut task = UiTask::new(Arc::new(std::sync::Mutex::new(Some(job))));
    post_task(ThreadId::UI, Some(&mut task)) != 0
}

/// Runs `f` on the CEF UI thread after `delay`. Returns false if CEF is not
/// running.
pub fn post_to_ui_after(delay: std::time::Duration, f: impl FnOnce() + Send + 'static) -> bool {
    let job: Box<dyn FnOnce() + Send> = Box::new(f);
    let mut task = UiTask::new(Arc::new(std::sync::Mutex::new(Some(job))));
    let ms = i64::try_from(delay.as_millis()).unwrap_or(i64::MAX);
    post_delayed_task(ThreadId::UI, Some(&mut task), ms) != 0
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
