//! The integrated macOS browser: the native chrome with a CEF browser in each tab.
//!
//! Everything here runs on the main thread, which is CEF's UI thread on macOS.
//! The windows live in a thread local so page events, posted back to the UI thread,
//! can reach the window that holds their tab.
//!
//! All windows share one map of Chromium browsers, keyed by tab, so a tab dragged to
//! another window keeps its page. Private windows create their browsers in one shared
//! in-memory request context, under a private `tandem-session` session. Both end when
//! the last private window closes. See ADR 0010.

use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::{cell::RefCell, sync::Arc, sync::Mutex};

use anyhow::Context as _;
use objc2::{MainThreadMarker, MainThreadOnly as _, rc::Retained};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_core::{Control, SessionId, TabId};
use tandem_engine_cef::download::{DownloadReport, DownloadState};
use tandem_engine_cef::embed::{
    EmbeddedBrowser, LiveBrowser, PageEvent, PageEvents, cancel_download, post_to_ui,
};
use tandem_engine_cef::private::PrivateContext;
use tandem_session::SessionStore as Cookies;
use tandem_ui_mac::mac::{BrowserChrome, BrowserWindows, ContentSource, page_background};
use tandem_ui_mac::model::{
    Browser, Command, DownloadId, DownloadStatus, DownloadUpdate, FindRequest, NavState, Sidebar,
    Tab, WindowKind,
};
use tandem_ui_mac::store::{self, SessionStore};

use crate::control::ControlReporter;

use crate::{page_tools, passkeys, problems};

/// Name of the first space in a new profile.
const FIRST_SPACE: &str = "Personal";

thread_local! {
    /// Every browser window. Set once CEF is ready.
    static WINDOWS: RefCell<Option<Rc<BrowserWindows>>> = const { RefCell::new(None) };
    /// The window whose tabs the session file saves: the first one, restored on launch.
    static SAVED: RefCell<Option<Rc<BrowserChrome>>> = const { RefCell::new(None) };
    /// The history writer every normal window shares, kept to flush it on quit.
    static HISTORY: RefCell<Option<Arc<tandem_history::HistoryWriter>>> =
        const { RefCell::new(None) };
}

/// Opens the browser window. Call on the main thread from CEF's ready hook.
///
/// Restores the last session from the profile. Opens `url` in a new tab when given,
/// and `first_url` when there is no saved session. Only the active tab loads now;
/// the chrome asks for a page view the first time each other tab is shown.
/// `reporter` tells the broker when the human takes over or hands back an agent's tab.
/// Private windows take their sessions from `cookies`.
pub(crate) fn open(
    url: Option<&str>,
    first_url: &str,
    reporter: ControlReporter,
    cookies: Arc<Cookies>,
) -> anyhow::Result<()> {
    let mtm = MainThreadMarker::new().context("the chrome must run on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let profile = tandem_core::paths::default_profile_dir();
    let (mut browser, sidebar) = match store::load(&profile) {
        Some(saved) => saved.restore(),
        None => {
            let mut browser = Browser::new(FIRST_SPACE);
            if url.is_none() {
                browser.open_tab(first_url, "");
            }
            (browser, Sidebar::default())
        }
    };
    if let Some(url) = url {
        browser.open_tab(url, "");
    }

    let pages: Pages = Rc::default();
    let private: Rc<RefCell<Weak<PrivateSession>>> = Rc::default();
    let factory = Box::new(move |kind: WindowKind| -> Box<dyn ContentSource> {
        let private = match kind {
            WindowKind::Normal => None,
            WindowKind::Private => {
                let session = PrivateSession::shared(&private, &cookies);
                if session.is_none() {
                    tracing::error!("no private context. this private window cannot load pages");
                }
                session
            }
        };
        Box::new(CefContent {
            pages: Rc::clone(&pages),
            reporter: reporter.clone(),
            kind,
            private,
            shown: Arc::default(),
        })
    });

    let windows = Rc::new(BrowserWindows::new(mtm, FIRST_SPACE, factory));
    windows.install_menu(&app);
    // History records normal windows only. A private window leaves no trace.
    // Writes run on the history writer's thread, so a commit never stalls input.
    match tandem_history::HistoryStore::open(&profile)
        .and_then(|store| tandem_history::HistoryWriter::start(Arc::new(store)))
    {
        Ok(writer) => {
            let writer = Arc::new(writer);
            HISTORY.with(|h| *h.borrow_mut() = Some(Arc::clone(&writer)));
            windows.on_open(move |chrome| {
                if !chrome.kind().is_private() {
                    chrome.record_history_to(Arc::clone(&writer));
                }
            });
        }
        Err(error) => tracing::error!(%error, "history will not be recorded"),
    }
    crate::imports::merge_in_background(profile.clone());
    // Set before the first window opens, so its first page events find it.
    WINDOWS.with(|w| *w.borrow_mut() = Some(Rc::clone(&windows)));
    let chrome = windows
        .open_with(browser)
        .context("opening the first window")?;
    match SessionStore::start(&profile) {
        Ok(store) => chrome.save_session_to(store, sidebar),
        Err(error) => tracing::error!(%error, "the session will not be saved"),
    }
    SAVED.with(|s| *s.borrow_mut() = Some(chrome));
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    tracing::info!("browser window open");
    crate::settings::install(mtm);
    Ok(())
}

/// Writes any pending session change and queued history. Call after the run loop
/// ends, before quitting.
pub(crate) fn flush_session() {
    SAVED.with(|s| {
        if let Some(chrome) = s.borrow().as_ref() {
            chrome.flush_session();
        }
    });
    HISTORY.with(|h| {
        if let Some(writer) = h.borrow().as_ref() {
            writer.flush();
        }
    });
}

/// How often to look for idle tabs to unload. Unloading is not urgent, so a
/// minute late is fine.
const UNLOAD_CHECK: std::time::Duration = std::time::Duration::from_secs(60);

/// Checks every window for idle tabs once a minute, for as long as the app runs.
/// The timer thread only posts the check to the main thread, which does the work.
pub(crate) fn start_unloader() {
    let spawned = std::thread::Builder::new()
        .name("tandem-tab-unloader".to_owned())
        .spawn(|| {
            loop {
                std::thread::sleep(UNLOAD_CHECK);
                let posted = post_to_ui(|| {
                    if let Some(windows) = windows() {
                        windows.each(|chrome| chrome.unload_idle_tabs());
                    }
                });
                if !posted {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "idle tabs will not unload");
    }
}

/// The windows, if the chrome is up.
fn windows() -> Option<Rc<BrowserWindows>> {
    WINDOWS.with(|w| w.borrow().clone())
}

/// Opens URLs from other apps as tabs in the normal window the human used last, or
/// in a new normal window. Never in a private window.
pub(crate) fn open_urls(urls: &[String]) {
    let Some(windows) = windows() else { return };
    let mut urls = urls.iter();
    let chrome = match windows.most_recent_normal() {
        Some(chrome) => chrome,
        None => {
            let Some(first) = urls.next() else { return };
            if windows
                .open_window(WindowKind::Normal, Some(first))
                .is_none()
            {
                return;
            }
            let Some(chrome) = windows.most_recent_normal() else {
                return;
            };
            chrome
        }
    };
    for url in urls {
        chrome.open_tab(url);
    }
    chrome.show();
}

/// The Essentials of the normal window the human used last.
pub(crate) fn essential_urls() -> Vec<String> {
    windows()
        .and_then(|w| w.most_recent_normal())
        .map(|chrome| chrome.essential_urls())
        .unwrap_or_default()
}

/// Adds Essentials to the normal window the human used last.
pub(crate) fn add_essentials(pages: &[(String, String)]) {
    if let Some(chrome) = windows().and_then(|w| w.most_recent_normal()) {
        let added = chrome.add_essential_pages(pages);
        tracing::info!(added, "essentials added");
    }
}

/// Runs `f` on every open window, and on every window that opens later.
pub(crate) fn with_every_window(f: impl Fn(&BrowserChrome) + 'static) {
    let Some(windows) = windows() else { return };
    windows.each(&f);
    windows.on_open(f);
}

/// Runs `f` on the window that holds `tab`, if it is open.
pub(crate) fn with_tab<R>(tab: TabId, f: impl FnOnce(&BrowserChrome) -> R) -> Option<R> {
    windows()?.with_tab(tab, f)
}

/// Sends a page's events to the window that holds its tab, outside the CEF callback
/// that raised them.
fn events_for(tab: TabId) -> PageEvents {
    Arc::new(move |event: PageEvent| {
        post_to_ui(move || {
            let Some(windows) = windows() else { return };
            windows.with_tab(tab, |chrome| match event {
                PageEvent::Title(title) => chrome.set_tab_title(tab, &title),
                PageEvent::Address(url) => {
                    chrome.set_tab_url(tab, &url);
                    page_tools::address_changed(tab, &url);
                    problems::address_changed(tab, &url);
                }
                PageEvent::Favicon(png) => chrome.set_tab_favicon(tab, png),
                PageEvent::FindResult { active, total } => {
                    chrome.set_find_count(tab, active, total);
                }
                PageEvent::Fullscreen(on) => chrome.set_tab_fullscreen(tab, on),
                PageEvent::Audio(playing) => chrome.set_tab_audio(tab, playing),
                PageEvent::LinkHover(url) => chrome.set_link_hover(tab, &url),
                PageEvent::OpenTab(url) => {
                    chrome.open_tab(&url);
                }
                PageEvent::Download(report) => {
                    chrome.download_changed(Some(tab), update_of(report))
                }
                PageEvent::Search(text) => {
                    chrome.open_tab(&chrome.search_url(&text));
                }
                PageEvent::LoadFailed { url, code } => problems::load_failed(tab, &url, code),
                PageEvent::Crashed => problems::crashed(tab),
                PageEvent::LoadStarted => problems::load_started(tab),
                PageEvent::Loading {
                    loading,
                    can_go_back,
                    can_go_forward,
                } => {
                    problems::history_changed(tab, can_go_back);
                    chrome.set_tab_nav(
                        tab,
                        NavState {
                            loading,
                            can_go_back,
                            can_go_forward,
                        },
                    );
                }
            });
        });
    })
}

/// The chrome's view of an engine download report.
fn update_of(report: DownloadReport) -> DownloadUpdate {
    DownloadUpdate {
        id: DownloadId(report.id),
        path: report.path,
        received: report.received,
        total: report.total,
        status: match report.state {
            DownloadState::InProgress => DownloadStatus::InProgress,
            DownloadState::Complete => DownloadStatus::Done,
            DownloadState::Cancelled => DownloadStatus::Cancelled,
            DownloadState::Failed => DownloadStatus::Failed,
        },
    }
}

/// One Chromium browser per tab, across every window. A tab's entry exists from
/// the moment its view is made. The browser itself arrives a moment later, and
/// work sent through `with_page` before then waits for it.
type Pages = Rc<RefCell<HashMap<TabId, EmbeddedBrowser>>>;

/// The private browsing session every open private window shares.
///
/// Dropped when the last private window closes. That releases the in-memory request
/// context, so Chromium forgets its cookies and cache, and ends the tandem session.
struct PrivateSession {
    context: PrivateContext,
    session: SessionId,
    cookies: Arc<Cookies>,
}

impl PrivateSession {
    /// The live private session, or a new one if no private window is open.
    fn shared(slot: &RefCell<Weak<PrivateSession>>, cookies: &Arc<Cookies>) -> Option<Rc<Self>> {
        if let Some(live) = slot.borrow().upgrade() {
            return Some(live);
        }
        let context = PrivateContext::new()?;
        let session = Rc::new(Self {
            context,
            session: cookies.open_private(),
            cookies: Arc::clone(cookies),
        });
        *slot.borrow_mut() = Rc::downgrade(&session);
        Some(session)
    }
}

impl Drop for PrivateSession {
    fn drop(&mut self) {
        self.cookies.close_private(self.session);
        tracing::info!(session = %self.session, "private browsing ended");
    }
}

/// Gives every tab in one window a Chromium browser.
struct CefContent {
    pages: Pages,
    reporter: ControlReporter,
    kind: WindowKind,
    private: Option<Rc<PrivateSession>>,
    /// Tabs this window shows now. Work queued for a browser still being made
    /// checks it, so a tab hidden before its browser arrived never takes focus.
    shown: Arc<Mutex<HashSet<TabId>>>,
}

impl CefContent {
    /// Runs `f` on a tab's browser, if it has one. If the browser is still being
    /// made, `f` runs when it arrives.
    fn with_page(&self, tab: TabId, f: impl FnOnce(&LiveBrowser) + Send + 'static) {
        if let Some(page) = self.pages.borrow().get(&tab) {
            page.with_live(f);
        }
    }
}

/// Locks a set that only the main thread touches, so poisoning cannot matter.
fn lock<T>(set: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    set.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// URL for a tab, with a blank page for tabs that have none yet.
fn url_of(tab: &Tab) -> &str {
    if tab.url.is_empty() {
        "about:blank"
    } else {
        &tab.url
    }
}

impl ContentSource for CefContent {
    fn view_for_tab(&mut self, tab: &Tab, mtm: MainThreadMarker) -> Retained<NSView> {
        // The chrome resizes this view to fill the content area. CEF's own view
        // follows it through autoresizing.
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1024.0, 768.0));
        let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
        view.setAutoresizesSubviews(true);
        if self.kind.is_private() && self.private.is_none() {
            // Never fall back to the shared profile for a private tab.
            return view;
        }
        let context = self.private.as_ref().map(|p| &p.context);
        // The page starts on the sheet behind it, in the current appearance.
        let background = page_background(&view);
        match EmbeddedBrowser::create_in(
            &view,
            url_of(tab),
            background,
            events_for(tab.id),
            context,
        ) {
            Some(page) => {
                page_tools::attach(tab.id, &view, mtm);
                problems::attach(tab.id, &view);
                let id = tab.id;
                page.with_live(move |live| {
                    page_tools::set_tools(id, live.tools());
                    problems::set_browser(id, live.clone());
                    passkeys::track(live.id(), id);
                });
                self.pages.borrow_mut().insert(tab.id, page);
            }
            None => tracing::error!(tab = %tab.id, "cef could not create a browser"),
        }
        view
    }

    fn navigate(&mut self, tab: &Tab) {
        let url = url_of(tab).to_owned();
        self.with_page(tab.id, move |page| page.load(&url));
    }

    fn tab_closed(&mut self, tab: TabId) {
        lock(&self.shown).remove(&tab);
        page_tools::detach(tab);
        problems::detach(tab);
        passkeys::untrack(tab);
        let page = self.pages.borrow_mut().remove(&tab);
        drop(page);
    }

    fn tab_shown(&mut self, tab: TabId) {
        lock(&self.shown).insert(tab);
        let shown = Arc::clone(&self.shown);
        self.with_page(tab, move |page| {
            if !lock(&shown).contains(&tab) {
                // Hidden again before the browser arrived. Leave focus alone.
                return;
            }
            page.set_hidden(false);
            // A dialog or permission prompt waiting on this tab takes focus first.
            if !crate::prompts::focus(page.id()) {
                page.focus();
            }
        });
    }

    fn tab_hidden(&mut self, tab: TabId) {
        lock(&self.shown).remove(&tab);
        self.with_page(tab, |page| page.set_hidden(true));
    }

    fn find(&mut self, tab: TabId, request: &FindRequest) {
        let FindRequest {
            query,
            forward,
            find_next,
        } = request.clone();
        self.with_page(tab, move |page| page.find(&query, forward, find_next));
    }

    fn stop_finding(&mut self, tab: TabId) {
        self.with_page(tab, LiveBrowser::stop_finding);
    }

    fn set_muted(&mut self, tab: TabId, muted: bool) {
        self.with_page(tab, move |page| page.set_audio_muted(muted));
    }

    fn exit_fullscreen(&mut self, tab: TabId) {
        self.with_page(tab, LiveBrowser::exit_fullscreen);
    }

    fn page_command(&mut self, tab: TabId, command: Command) {
        if !self.pages.borrow().contains_key(&tab) {
            return;
        }
        match command {
            Command::Back => self.with_page(tab, LiveBrowser::back),
            Command::Forward => self.with_page(tab, LiveBrowser::forward),
            Command::Reload => self.with_page(tab, LiveBrowser::reload),
            Command::Stop => self.with_page(tab, LiveBrowser::stop),
            // Zoom and the other tools wait for the browser like everything else.
            other => self.with_page(tab, move |_| page_tools::command(tab, other)),
        }
    }

    fn control_changed(&mut self, tab: TabId, control: &Control) {
        self.reporter.report(tab, control);
    }

    fn cancel_download(&mut self, id: DownloadId) {
        cancel_download(id.0);
    }
}
