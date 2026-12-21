//! Handles to an embedded page's browser: [`LiveBrowser`] on the UI thread, and
//! [`BrowserHandle`] for any thread.

use objc2::rc::Retained;

use super::*;

/// A page's browser, for use from any thread. Work runs on the CEF UI thread.
///
/// It does not keep the page open: once the app drops the [`EmbeddedBrowser`], work
/// sent here is dropped too, and [`BrowserHandle::call`] fails with `Closed`.
#[derive(Clone)]
pub struct BrowserHandle {
    pub(super) slot: Slot<LiveBrowser>,
    pub(super) owner: OwnerSlot,
}

impl std::fmt::Debug for BrowserHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserHandle")
            .field("id", &self.slot.live().map(|b| b.id()))
            .finish()
    }
}

impl BrowserHandle {
    /// Runs `f` on the browser on the UI thread, once it has arrived, and returns
    /// what it returns.
    pub(crate) async fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&LiveBrowser) -> R + Send + 'static,
    ) -> Result<R, tandem_engine::EngineError> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let slot = self.slot.clone();
        let posted = post_to_ui(move || {
            slot.run(move |live| {
                let _ = tx.send(f(live));
            });
        });
        if !posted {
            return Err(tandem_engine::EngineError::Unsupported {
                what: "cef runtime not running".to_owned(),
            });
        }
        rx.await.map_err(|_| tandem_engine::EngineError::Closed)
    }

    /// Runs `f` on the browser on the UI thread, once it has arrived, without
    /// waiting for it.
    pub(crate) fn run_on_ui(&self, f: impl FnOnce(&LiveBrowser) + Send + 'static) {
        let slot = self.slot.clone();
        post_to_ui(move || slot.run(f));
    }

    /// The main frame's URL, once the browser has arrived. UI thread only.
    #[must_use]
    pub fn url(&self) -> Option<String> {
        self.slot.live().and_then(|live| live.url())
    }

    /// Whether an agent drives this page now.
    pub(crate) fn is_owned(&self) -> bool {
        self.owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Sets the agent driving this page.
    pub(crate) fn set_owner(&self, owner: tandem_engine::PageOwner) {
        *self.owner.lock().unwrap_or_else(PoisonError::into_inner) = Some(owner);
    }
}

/// A browser that has arrived. A cheap handle: cloning it does not make a page,
/// and dropping it does not close one. [`EmbeddedBrowser`] owns the page.
#[derive(Clone)]
pub struct LiveBrowser {
    pub(crate) browser: Browser,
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

    /// Loads `url` as a page loading ahead: it says so to the server, and the
    /// first dialog, popup, download, login, permission or other app it asks for
    /// is refused and told to `refused`. See [`crate::ahead`].
    pub fn load_ahead(&self, url: &str, refused: crate::ahead::Refused) {
        crate::ahead::hold(self.id(), refused);
        self.load(url);
    }

    /// The human opened this page loading ahead. It is a page like any other now.
    pub fn end_ahead(&self) {
        crate::ahead::release(self.id());
    }

    /// Asks sites for their phone layout, or the desktop one again. Applies from
    /// the next request, so reload or load after it. See [`crate::mobile_agent`].
    pub fn set_mobile_user_agent(&self, mobile: bool) {
        if let Some(host) = self.browser.host() {
            let params = crate::mobile_agent::params(mobile);
            super::devtools::send_once(&host, crate::mobile_agent::METHOD, params);
        }
    }

    /// Goes back in history, if it can.
    pub fn back(&self) {
        if self.browser.can_go_back() != 0 {
            super::load::step_asked(self.browser.identifier());
            self.browser.go_back();
        }
    }

    /// Goes forward in history, if it can.
    pub fn forward(&self) {
        if self.browser.can_go_forward() != 0 {
            super::load::step_asked(self.browser.identifier());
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

    /// Reloads the page without tailors. The next page it loads has them again.
    pub fn reload_without_tailors(&self) {
        crate::tailors::reload_without(&self.browser);
    }

    /// Shows a tailor's CSS on this page while the human reviews it, or takes it off
    /// with `None`. Its JS never runs before approval.
    pub fn preview_tailor_css(&self, css: Option<&str>) {
        crate::tailors::preview_css(&self.browser, css);
    }

    /// The URL of the page showing now.
    #[must_use]
    pub fn url(&self) -> Option<String> {
        let url = CefString::from(&self.browser.main_frame()?.url()).to_string();
        (!url.is_empty()).then_some(url)
    }

    /// Ends the renderer of a page that stopped responding. The page then reports
    /// [`PageEvent::Crashed`] as killed, and loads again like any ended page.
    /// Returns false when Chromium has not called the page hung yet, so it cannot be
    /// ended this way.
    #[must_use]
    pub fn end_unresponsive(&self) -> bool {
        hang::end_hung(self.id())
    }

    /// The other browsers whose page shares this page's renderer process, so a
    /// crash or [`Self::end_unresponsive`] ends them too. Empty when it shares
    /// with none, or before its page has loaded. See [`crate::share_renderers`].
    #[must_use]
    pub fn sharing_renderer(&self) -> Vec<i32> {
        crate::renderer_sites::with(|frames| frames.sharing_page_process(self.id()))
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

    /// The browser's own view, inside the view the page was made in. Something drawn
    /// above it in the same superview travels with the tab. `None` once closed.
    #[must_use]
    pub fn view(&self) -> Option<Retained<NSView>> {
        let handle = self.browser.host()?.window_handle();
        // SAFETY: on macOS CEF's window handle is the browser's `NSView`, alive while
        // the browser is. Retaining keeps it valid for as long as we hold it.
        unsafe { Retained::retain(handle.cast::<NSView>()) }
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
        super::quiet_neighbours::shown(self.id(), !hidden);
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
    pub(super) fn remove_view(&self) {
        hang::untrack(self.id());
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

    /// Asks the page where it is scrolled. The answer comes as [`PageEvent::Place`].
    pub fn ask_place(&self) {
        place::ask(&self.browser);
    }

    /// Asks the page what color it shows at `point`, over `canvas`, the `0xAARRGGBB`
    /// it draws on. The answer comes as [`PageEvent::EdgeColor`].
    pub fn ask_edge_color(&self, point: crate::edge::EdgePoint, canvas: u32) {
        edge::ask(&self.browser, point, canvas);
    }

    /// Scrolls the page back to `place` once it commits, if it commits that URL.
    /// For a browser just made to load a tab again. See [`crate::place`].
    pub fn return_to(&self, place: crate::place::Place) {
        place::return_to(self.id(), place);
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
        // Its view may go before CEF reports the close, so the hang watch must
        // stop reading it now.
        hang::untrack(self.id());
        if let Some(host) = self.browser.host() {
            host.close_browser(1);
        }
    }
}
