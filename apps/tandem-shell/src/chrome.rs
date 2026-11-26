//! The integrated macOS browser: the native chrome with a CEF browser in each tab.
//!
//! Everything here runs on the main thread, which is CEF's UI thread on macOS.
//! The chrome lives in a thread local so page events, posted back to the UI thread,
//! can reach it.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use anyhow::Context as _;
use objc2::{MainThreadMarker, MainThreadOnly as _, rc::Retained};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_core::{Control, TabId};
use tandem_engine_cef::download::{DownloadReport, DownloadState};
use tandem_engine_cef::embed::{
    EmbeddedBrowser, PageEvent, PageEvents, cancel_download, post_to_ui,
};
use tandem_ui_mac::mac::{BrowserChrome, ContentSource};
use tandem_ui_mac::model::{
    Browser, Command, DownloadId, DownloadStatus, DownloadUpdate, FindRequest, NavState, Sidebar,
    Tab,
};
use tandem_ui_mac::store::{self, SessionStore};

use crate::control::ControlReporter;

use crate::page_tools;

thread_local! {
    /// The one browser window. Set once CEF is ready, cleared on quit.
    static CHROME: RefCell<Option<BrowserChrome>> = const { RefCell::new(None) };
}

/// Opens the browser window. Call on the main thread from CEF's ready hook.
///
/// Restores the last session from the profile. Opens `url` in a new tab when given,
/// and `first_url` when there is no saved session. Only the active tab loads now;
/// the chrome asks for a page view the first time each other tab is shown.
/// `reporter` tells the broker when the human takes over or hands back an agent's tab.
pub(crate) fn open(
    url: Option<&str>,
    first_url: &str,
    reporter: ControlReporter,
) -> anyhow::Result<()> {
    let mtm = MainThreadMarker::new().context("the chrome must run on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let profile = tandem_core::paths::default_profile_dir();
    let (mut browser, sidebar) = match store::load(&profile) {
        Some(saved) => saved.restore(),
        None => {
            let mut browser = Browser::new("Personal");
            if url.is_none() {
                browser.open_tab(first_url, "");
            }
            (browser, Sidebar::default())
        }
    };
    if let Some(url) = url {
        browser.open_tab(url, "");
    }

    let chrome = BrowserChrome::new(mtm, browser, Box::new(CefContent::new(reporter)));
    match SessionStore::start(&profile) {
        Ok(store) => chrome.save_session_to(store, sidebar),
        Err(error) => tracing::error!(%error, "the session will not be saved"),
    }
    match tandem_history::HistoryStore::open(&profile) {
        Ok(history) => chrome.record_history_to(Arc::new(history)),
        Err(error) => tracing::error!(%error, "history will not be recorded"),
    }
    chrome.install_menu(&app);
    chrome.set_quit_on_close(true);
    chrome.show();
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    if let Some(window) = chrome.window() {
        tracing::info!(window = window.windowNumber(), "browser window open");
    }
    CHROME.with(|c| *c.borrow_mut() = Some(chrome));
    crate::settings::install(mtm);
    Ok(())
}

/// Writes any pending session change. Call after the run loop ends, before quitting.
pub(crate) fn flush_session() {
    with_chrome(BrowserChrome::flush_session);
}

/// Runs `f` on the chrome, if it is still open.
pub(crate) fn with_chrome(f: impl FnOnce(&BrowserChrome)) {
    CHROME.with(|c| {
        if let Some(chrome) = c.borrow().as_ref() {
            f(chrome);
        }
    });
}

/// Sends a page's events to the chrome, outside the CEF callback that raised them.
fn events_for(tab: TabId) -> PageEvents {
    Arc::new(move |event: PageEvent| {
        post_to_ui(move || {
            with_chrome(|chrome| match event {
                PageEvent::Title(title) => chrome.set_tab_title(tab, &title),
                PageEvent::Address(url) => {
                    chrome.set_tab_url(tab, &url);
                    page_tools::address_changed(tab, &url);
                }
                PageEvent::Favicon(png) => chrome.set_tab_favicon(tab, png),
                PageEvent::FindResult { active, total } => {
                    chrome.set_find_count(tab, active, total);
                }
                PageEvent::Fullscreen(on) => chrome.set_tab_fullscreen(tab, on),
                PageEvent::Audio(playing) => chrome.set_tab_audio(tab, playing),
                PageEvent::OpenTab(url) => {
                    chrome.open_tab(&url);
                }
                PageEvent::Download(report) => {
                    chrome.download_changed(Some(tab), update_of(report))
                }
                PageEvent::Search(text) => {
                    chrome.open_tab(&chrome.search_url(&text));
                }
                PageEvent::Loading {
                    loading,
                    can_go_back,
                    can_go_forward,
                } => chrome.set_tab_nav(
                    tab,
                    NavState {
                        loading,
                        can_go_back,
                        can_go_forward,
                    },
                ),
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

/// Gives every tab a Chromium browser.
struct CefContent {
    pages: HashMap<TabId, EmbeddedBrowser>,
    reporter: ControlReporter,
}

impl CefContent {
    fn new(reporter: ControlReporter) -> Self {
        Self {
            pages: HashMap::new(),
            reporter,
        }
    }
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
        match EmbeddedBrowser::create(&view, url_of(tab), events_for(tab.id)) {
            Some(page) => {
                page_tools::attach(tab.id, page.tools(), &view, mtm);
                self.pages.insert(tab.id, page);
            }
            None => tracing::error!(tab = %tab.id, "cef could not create a browser"),
        }
        view
    }

    fn navigate(&mut self, tab: &Tab) {
        if let Some(page) = self.pages.get(&tab.id) {
            page.load(url_of(tab));
        }
    }

    fn tab_closed(&mut self, tab: TabId) {
        page_tools::detach(tab);
        self.pages.remove(&tab);
    }

    fn tab_shown(&mut self, tab: TabId) {
        if let Some(page) = self.pages.get(&tab) {
            // A dialog or permission prompt waiting on this tab takes focus first.
            if !crate::prompts::focus(page.id()) {
                page.focus();
            }
        }
    }

    fn find(&mut self, tab: TabId, request: &FindRequest) {
        if let Some(page) = self.pages.get(&tab) {
            page.find(&request.query, request.forward, request.find_next);
        }
    }

    fn stop_finding(&mut self, tab: TabId) {
        if let Some(page) = self.pages.get(&tab) {
            page.stop_finding();
        }
    }

    fn set_muted(&mut self, tab: TabId, muted: bool) {
        if let Some(page) = self.pages.get(&tab) {
            page.set_audio_muted(muted);
        }
    }

    fn exit_fullscreen(&mut self, tab: TabId) {
        if let Some(page) = self.pages.get(&tab) {
            page.exit_fullscreen();
        }
    }

    fn page_command(&mut self, tab: TabId, command: Command) {
        let Some(page) = self.pages.get(&tab) else {
            return;
        };
        match command {
            Command::Back => page.back(),
            Command::Forward => page.forward(),
            Command::Reload => page.reload(),
            Command::Stop => page.stop(),
            other => page_tools::command(tab, other),
        }
    }

    fn control_changed(&mut self, tab: TabId, control: &Control) {
        self.reporter.report(tab, control);
    }

    fn cancel_download(&mut self, id: DownloadId) {
        cancel_download(id.0);
    }
}
