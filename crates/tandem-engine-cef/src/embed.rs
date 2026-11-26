//! Browsers embedded in a view the app owns. macOS only.
//!
//! [`crate::page`] gives each page its own CEF top level window. This module instead
//! puts a Chromium browser inside an `NSView` the app supplies, such as a tab's content
//! area in the native chrome. Everything here runs on the CEF UI thread, which on
//! macOS is the main thread, so [`EmbeddedBrowser`] is not `Send`.
//!
//! The page reports titles, URLs, favicons, loading state, find results and new window requests through a [`PageEvents`]
//! callback. It is called from inside CEF, so it should queue work with
//! [`post_to_ui`] rather than touch the app's views directly.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use cef::*;
use objc2_app_kit::NSView;

use crate::page;

mod find;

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
    /// Loading started or stopped, or history changed.
    Loading {
        /// The page is loading.
        loading: bool,
        /// History has a page to go back to.
        can_go_back: bool,
        /// History has a page to go forward to.
        can_go_forward: bool,
    },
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

/// Largest favicon edge to fetch, in pixels. Twice the 16 point row icon, for Retina.
const FAVICON_PX: u32 = 32;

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
pub struct EmbeddedBrowser {
    browser: Browser,
}

impl std::fmt::Debug for EmbeddedBrowser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedBrowser")
            .field("id", &self.browser.identifier())
            .finish()
    }
}

impl EmbeddedBrowser {
    /// Creates a browser filling `parent` and starts loading `url`.
    ///
    /// Call on the main thread while CEF runs. Returns `None` if CEF refuses.
    #[must_use]
    pub fn create(parent: &NSView, url: &str, events: PageEvents) -> Option<Self> {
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
        let mut client = EmbedClient::new(events, Arc::default());
        let browser = browser_host_create_browser_sync(
            Some(&info),
            Some(&mut client),
            Some(&CefString::from(url)),
            Some(&BrowserSettings::default()),
            None,
            None,
        )?;
        tracing::info!(
            browser = browser.identifier(),
            url,
            "embedded browser created"
        );
        Some(Self { browser })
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

    /// Reloads the page.
    pub fn reload(&self) {
        self.browser.reload();
    }

    /// Stops loading the page.
    pub fn stop(&self) {
        self.browser.stop_load();
    }

    /// Gives the page keyboard focus.
    pub fn focus(&self) {
        if let Some(host) = self.browser.host() {
            host.set_focus(1);
        }
    }
}

impl Drop for EmbeddedBrowser {
    fn drop(&mut self) {
        if let Some(host) = self.browser.host() {
            // Force: the tab is already gone from the chrome, so skip unload prompts.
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

wrap_client! {
    struct EmbedClient {
        events: PageEvents,
        favicon: FaviconRequest,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(EmbedDisplayHandler::new(
                self.events.clone(),
                self.favicon.clone(),
            ))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(EmbedLifeSpanHandler::new(self.events.clone()))
        }

        fn find_handler(&self) -> Option<FindHandler> {
            Some(find::handler(self.events.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(EmbedLoadHandler::new(
                self.events.clone(),
                self.favicon.clone(),
            ))
        }
    }
}

wrap_load_handler! {
    struct EmbedLoadHandler {
        events: PageEvents,
        favicon: FaviconRequest,
    }

    impl LoadHandler {
        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: i32,
        ) {
            let Some(frame) = frame.filter(|f| f.is_main() != 0) else {
                return;
            };
            let Some(browser) = browser else {
                return;
            };
            // CEF often reports no icon URLs, even for pages that declare them.
            // Then read the icon links from the page source, ending with the
            // site's /favicon.ico, as other browsers do.
            let reported = !self.favicon.lock().unwrap_or_else(PoisonError::into_inner).is_empty();
            if reported {
                return;
            }
            let page = CefString::from(&frame.url()).to_string();
            let mut visitor = IconLinkVisitor::new(
                browser.clone(),
                page,
                self.favicon.clone(),
                self.events.clone(),
            );
            frame.source(Some(&mut visitor));
        }

        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            (self.events)(PageEvent::Loading {
                loading: is_loading != 0,
                can_go_back: can_go_back != 0,
                can_go_forward: can_go_forward != 0,
            });
        }
    }
}

wrap_display_handler! {
    struct EmbedDisplayHandler {
        events: PageEvents,
        favicon: FaviconRequest,
    }

    impl DisplayHandler {
        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            let urls: Vec<String> = icon_urls
                .map(|list| list.clone().into_iter().filter(|u| !u.is_empty()).collect())
                .unwrap_or_default();
            let Some(browser) = browser.filter(|_| !urls.is_empty()) else {
                return;
            };
            *self.favicon.lock().unwrap_or_else(PoisonError::into_inner) = urls.clone();
            fetch_favicon(browser, urls, 0, self.favicon.clone(), self.events.clone());
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let Some(title) = title {
                (self.events)(PageEvent::Title(title.to_string()));
            }
        }

        fn on_address_change(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            let main = frame.is_some_and(|f| f.is_main() != 0);
            if let (true, Some(url)) = (main, url) {
                // A new page: forget the last page's icon URLs.
                self.favicon.lock().unwrap_or_else(PoisonError::into_inner).clear();
                (self.events)(PageEvent::Address(url.to_string()));
            }
        }
    }
}

/// Favicon URLs for the page showing now. Empty until the page reports some or
/// finishes loading. A download whose list has since changed is stale and dropped.
type FaviconRequest = Arc<Mutex<Vec<String>>>;

wrap_string_visitor! {
    struct IconLinkVisitor {
        browser: Browser,
        page: String,
        current: FaviconRequest,
        events: PageEvents,
    }

    impl CefStringVisitor {
        fn visit(&self, string: Option<&CefString>) {
            let html = string.map(CefString::to_string).unwrap_or_default();
            let urls = crate::favicon::candidates(&html, &self.page);
            if urls.is_empty() {
                return;
            }
            {
                let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
                // The page reported its own icons, or moved on, while the source was read.
                let moved = self
                    .browser
                    .main_frame()
                    .is_none_or(|f| CefString::from(&f.url()).to_string() != self.page);
                if !current.is_empty() || moved {
                    return;
                }
                current.clone_from(&urls);
            }
            fetch_favicon(&self.browser, urls, 0, self.current.clone(), self.events.clone());
        }
    }
}

/// Downloads `urls[index]` and reports it as a [`PageEvent::Favicon`]. Tries the
/// next URL when one fails.
fn fetch_favicon(
    browser: &Browser,
    urls: Vec<String>,
    index: usize,
    current: FaviconRequest,
    events: PageEvents,
) {
    let Some(next) = urls.get(index) else {
        return;
    };
    let Some(host) = browser.host() else {
        return;
    };
    let url = CefString::from(next.as_str());
    let mut callback = FaviconCallback::new(browser.clone(), urls, index, current, events);
    host.download_image(Some(&url), 1, FAVICON_PX, 0, Some(&mut callback));
}

wrap_download_image_callback! {
    struct FaviconCallback {
        browser: Browser,
        urls: Vec<String>,
        index: usize,
        current: FaviconRequest,
        events: PageEvents,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: i32,
            image: Option<&mut Image>,
        ) {
            let stale = *self.current.lock().unwrap_or_else(PoisonError::into_inner) != self.urls;
            if stale {
                return;
            }
            if let Some(png) = image.and_then(|i| png_bytes(i)) {
                (self.events)(PageEvent::Favicon(png));
                return;
            }
            tracing::debug!(
                url = self.urls.get(self.index).map(String::as_str),
                status = http_status_code,
                "favicon failed, trying next"
            );
            fetch_favicon(
                &self.browser,
                self.urls.clone(),
                self.index + 1,
                self.current.clone(),
                self.events.clone(),
            );
        }
    }
}

/// Encodes the image as PNG at Retina scale. `None` for an empty image.
fn png_bytes(image: &Image) -> Option<Vec<u8>> {
    if image.is_empty() != 0 {
        return None;
    }
    // CEF returns nothing unless it can write the pixel size out.
    let (mut width, mut height) = (0, 0);
    let data = image.as_png(2.0, 1, Some(&mut width), Some(&mut height))?;
    let mut bytes = vec![0u8; data.size()];
    let read = data.data(Some(&mut bytes), 0);
    bytes.truncate(read);
    (!bytes.is_empty()).then_some(bytes)
}

wrap_life_span_handler! {
    struct EmbedLifeSpanHandler {
        events: PageEvents,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: i32,
            popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // Scripted popups get a window and keep their opener. Links open as tabs.
            crate::popup::on_before_popup(
                &self.events,
                target_url,
                target_disposition,
                user_gesture,
                popup_features,
                window_info,
                client,
            )
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                page::register_browser(browser.clone());
            }
        }

        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            // Returning 0 makes CEF close the browser's top level window, which is the
            // whole chrome. Only allow that when the app is quitting anyway. Otherwise
            // the chrome has already dropped the tab's view.
            i32::from(!QUITTING.load(Ordering::SeqCst))
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                tracing::info!(browser = browser.identifier(), "embedded browser closed");
                page::unregister_browser(browser.identifier(), QUITTING.load(Ordering::SeqCst));
            }
        }
    }
}
