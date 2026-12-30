//! Gives every tab in one window a Chromium browser, or a WebKit page for the streaming
//! sites of [`webkit_tabs`].
//!
//! [`CefContent`] implements [`ContentSource`] for one [`BrowserChrome`] window.
//! All windows share [`Pages`] so a tab dragged to another window keeps its page.
//! Private windows share one in-memory [`PrivateSession`], which ends when the
//! last private window closes.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};

use objc2::{MainThreadMarker, MainThreadOnly as _, rc::Retained};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_core::{Answer, Control, SessionId, TabId};
use tandem_engine_cef::download::{DownloadReport, DownloadState};
use tandem_engine_cef::edge::EdgePoint;
use tandem_engine_cef::embed::{
    EmbeddedBrowser, LiveBrowser, PageEvent, PageEvents, cancel_download, post_to_ui,
};
use tandem_engine_cef::pip::{self, PipReport};
use tandem_engine_cef::private::PrivateContext;
use tandem_ui_mac::mac::ContentSource;
use tandem_ui_mac::model::pip::{PipEvent, VideoSize};
use tandem_ui_mac::model::see_through::PagePoint;
use tandem_ui_mac::model::{
    Command, DownloadId, DownloadStatus, DownloadUpdate, FindRequest, NavState, Tab, UnloadReason,
    WindowKind,
};

use super::webkit_tabs;
use crate::control::ControlReporter;
use crate::{access_off, nearby_sign_in, page_tools, passkeys, problems, protected_media};

/// One Chromium browser per tab, across every window. A tab's entry exists from
/// the moment its view is made. The browser itself arrives a moment later, and
/// work sent through `with_page` before then waits for it.
pub(super) type Pages = Rc<RefCell<HashMap<TabId, EmbeddedBrowser>>>;

/// The private browsing session every open private window shares.
///
/// Dropped when the last private window closes. That releases the in-memory request
/// context, so Chromium forgets its cookies and cache.
pub(super) struct PrivateSession {
    context: PrivateContext,
    /// WebKit's half, made when the first streaming site opens.
    webkit: std::cell::OnceCell<tandem_webkit::Store>,
}

impl PrivateSession {
    /// The live private session, or a new one if no private window is open.
    pub(super) fn shared(slot: &RefCell<Weak<PrivateSession>>) -> Option<Rc<Self>> {
        if let Some(live) = slot.borrow().upgrade() {
            return Some(live);
        }
        let context = PrivateContext::new()?;
        let session = Rc::new(Self {
            context,
            webkit: std::cell::OnceCell::new(),
        });
        tracing::info!("private browsing started");
        *slot.borrow_mut() = Rc::downgrade(&session);
        Some(session)
    }

    /// WebKit's store for this session, in memory.
    pub(super) fn webkit(&self, mtm: MainThreadMarker) -> tandem_webkit::Store {
        self.webkit
            .get_or_init(|| tandem_webkit::Store::in_memory(mtm))
            .clone()
    }
}

impl Drop for PrivateSession {
    fn drop(&mut self) {
        tracing::info!("private browsing ended");
        crate::blocking::private_session_ended();
    }
}

/// Gives every tab in one window a Chromium browser.
pub(super) struct CefContent {
    pub(super) pages: Pages,
    pub(super) reporter: ControlReporter,
    pub(super) kind: WindowKind,
    pub(super) private: Option<Rc<PrivateSession>>,
    /// Tabs this window shows now. Work queued for a browser still being made
    /// checks it, so a tab hidden before its browser arrived never takes focus.
    pub(super) shown: Arc<Mutex<HashSet<TabId>>>,
}

impl CefContent {
    /// Runs `f` on a tab's browser, if it has one. If the browser is still being
    /// made, `f` runs when it arrives.
    fn with_page(&self, tab: TabId, f: impl FnOnce(&LiveBrowser) + Send + 'static) {
        if let Some(page) = self.pages.borrow().get(&tab) {
            page.with_live(f);
        }
    }

    /// Closes a tab's browser and lets go of everything that served it.
    fn drop_page(&self, tab: TabId) {
        super::set_aside::forget(tab);
        webkit_tabs::close(tab);
        self.detach_page(tab);
        let page = self.pages.borrow_mut().remove(&tab);
        drop(page);
    }

    /// Unloads a tab but keeps its browser and history, with
    /// `TANDEM_DISCARD_KEEPS_HISTORY`. False if it cannot, and nothing changed.
    fn set_page_aside(&self, tab: TabId) -> bool {
        let Some(page) = self.pages.borrow_mut().remove(&tab) else {
            return false;
        };
        match page.set_aside(move || super::set_aside::refused(tab)) {
            Ok(kept) => {
                self.detach_page(tab);
                super::set_aside::keep(tab, kept);
                tracing::info!(%tab, "tab unloaded, history kept");
                true
            }
            Err(page) => {
                self.pages.borrow_mut().insert(tab, page);
                false
            }
        }
    }

    /// True when the tab's page said it holds no unsent input.
    fn is_quiet(&self, tab: TabId) -> bool {
        let pages = self.pages.borrow();
        pages.get(&tab).and_then(|page| page.holds_input()) == Some(false)
    }

    /// Lets go of everything that served a tab's page, but not its browser.
    fn detach_page(&self, tab: TabId) {
        lock(&self.shown).remove(&tab);
        detach_services(tab);
    }
}

/// Lets go of everything that served a tab's page.
fn detach_services(tab: TabId) {
    crate::veils::detach(tab);
    crate::picture_book::detach(tab);
    crate::ghost_history::detach(tab);
    page_tools::detach(tab);
    problems::detach(tab);
    protected_media::detach(tab);
    crate::passwords::detach(tab);
    access_off::detach(tab);
    crate::tailor_review::detach(tab);
    passkeys::untrack(tab);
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

/// Sends a page's events to the window that holds its tab, outside the CEF callback
/// that raised them.
fn events_for(tab: TabId) -> PageEvents {
    Arc::new(move |event: PageEvent| {
        post_to_ui(move || {
            let Some(windows) = super::windows() else {
                return;
            };
            windows.with_tab(tab, |chrome| match event {
                PageEvent::Title(title) => chrome.set_tab_title(tab, &title),
                PageEvent::Address(url) => {
                    chrome.set_tab_url(tab, &url);
                    page_tools::address_changed(tab, &url);
                    problems::address_changed(tab, &url);
                    protected_media::address_changed(tab, &url);
                    access_off::address_changed(tab, &url);
                }
                PageEvent::Favicon(png) => chrome.set_tab_favicon(tab, png),
                PageEvent::FindResult { active, total } => {
                    chrome.set_find_count(tab, active, total);
                }
                PageEvent::Fullscreen(on) => chrome.set_tab_fullscreen(tab, on),
                PageEvent::Audio(playing) => chrome.set_tab_audio(tab, playing),
                PageEvent::PictureInPicture(report) => {
                    chrome.picture_in_picture(tab, pip_event(report));
                }
                PageEvent::LinkHover(url) => {
                    if !chrome.kind().is_private() && super::human_drives(chrome, tab) {
                        crate::picture_book::prefetch_for_tab(tab, &url);
                    }
                    chrome.set_link_hover(tab, &url);
                }
                PageEvent::Place(place) => crate::places::noted(tab, place),
                PageEvent::HistoryStep(step) => {
                    if step.cached {
                        // Served at once: a ghost over it gives way.
                        crate::veils::restored(tab);
                    }
                    if !chrome.kind().is_private() {
                        super::reloads::step(step);
                        if super::human_drives(chrome, tab) {
                            super::served::step(tab, step.cached, step.commit);
                        }
                    }
                }
                PageEvent::OpenTab(url) => {
                    chrome.open_tab(&url);
                }
                PageEvent::Glance(url) => chrome.open_glance(tab, &url),
                PageEvent::Download(report) => {
                    chrome.download_changed(Some(tab), update_of(report))
                }
                PageEvent::Search(text) => {
                    chrome.open_tab(&chrome.search_url(&text));
                }
                PageEvent::LoadFailed { url, code } => {
                    super::reloads::failed(tab);
                    super::served::failed(tab);
                    crate::veils::lift(tab);
                    crate::launch::page_failed(tab);
                    super::report::load_failed(tab);
                    problems::load_failed(tab, &url, code);
                }
                PageEvent::Crashed { status, .. } => problems::crashed(tab, status),
                PageEvent::Unresponsive => problems::unresponsive(tab),
                PageEvent::Responsive => problems::responsive(tab),
                PageEvent::Painted => {
                    crate::veils::painted(tab);
                    chrome.tab_painted(tab);
                }
                PageEvent::EdgeColor(color) => chrome.set_tab_page_color(tab, color),
                PageEvent::LoadTimed(load) => {
                    if !chrome.kind().is_private() && super::human_drives(chrome, tab) {
                        super::served::reported(tab, &load);
                    }
                }
                PageEvent::Navigating(url) => {
                    if !chrome.kind().is_private() && super::human_drives(chrome, tab) {
                        crate::veils::navigating(tab, &url);
                    }
                }
                PageEvent::ProtectedMediaRefused => protected_media::refused(tab),
                PageEvent::PasswordSaveOffered(offer) => crate::passwords::offered(tab, offer),
                PageEvent::NearbySignIn { frame_url, top_url } => {
                    let allowed = super::sign_in::check(tab, &frame_url, &top_url);
                    nearby_sign_in::started(tab, allowed.err());
                }
                PageEvent::AppLink(url) => {
                    post_to_ui(move || crate::account::app_link(tab, &url));
                }
                PageEvent::TailorsMenu => {
                    post_to_ui(move || crate::tailor_menu::show(tab));
                }
                PageEvent::LoadStarted { url } => {
                    if webkit_tabs::moves_there(chrome, tab, &url) {
                        post_to_ui(move || problems::start_over(tab, &url));
                        return;
                    }
                    super::reloads::committed(tab);
                    // A page loading ahead starts blank: only its real page counts.
                    if !url.is_empty() && url != "about:blank" {
                        super::served::committed(tab);
                    }
                    crate::veils::load_started(tab, &url);
                    crate::last_frames::navigated(&url);
                    crate::picture_book::navigated(&url);
                    crate::ghost_history::navigated(&url);
                    crate::ghost_history::committed(tab);
                    crate::launch::page_committed(tab);
                    problems::load_started(tab);
                    protected_media::load_started(tab, &url);
                    access_off::load_started(tab, &url);
                    crate::tailor_review::load_started(tab);
                }
                PageEvent::Loading {
                    loading,
                    can_go_back,
                    can_go_forward,
                } => {
                    problems::history_changed(tab, can_go_back);
                    super::relief::front::page_activity();
                    if !loading {
                        crate::veils::loaded(tab);
                        crate::picture_book::loaded(tab);
                    }
                    if !chrome.kind().is_private() {
                        super::report::loading_changed(tab, loading);
                        if !loading {
                            super::reloads::loaded(tab);
                            super::served::stopped(tab);
                        }
                    }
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

/// The chrome's view of a page's picture in picture report.
pub(super) fn pip_event(report: PipReport) -> PipEvent {
    let size = |s: tandem_engine_cef::pip::VideoSize| VideoSize {
        width: s.width,
        height: s.height,
    };
    match report {
        PipReport::Request(s) => PipEvent::Request(size(s)),
        PipReport::Exit => PipEvent::Exit,
        PipReport::Video(s) => PipEvent::Video(s.map(size)),
        PipReport::Playing(on) => PipEvent::Playing(on),
        PipReport::Call(on) => PipEvent::Call(on),
        PipReport::Enters(on) => PipEvent::Enters(on),
        PipReport::NoDocument => PipEvent::NoDocument,
        PipReport::Document(s) => PipEvent::Document(size(s)),
        PipReport::DocumentClosed => PipEvent::DocumentClosed,
    }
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

/// What it takes to give one tab a page, kept so a hung tab can start over, or move to
/// the other engine.
#[derive(Clone)]
struct PageStart {
    pages: Pages,
    view: Retained<NSView>,
    tab: TabId,
    private: Option<Rc<PrivateSession>>,
    profile: Option<SessionId>,
    /// Tabs this window shows, whose views have the content area's size. A new
    /// view has not been sized yet.
    shown: Arc<Mutex<HashSet<TabId>>>,
}

impl PageStart {
    /// Makes the tab's page, loading `url`, in WebKit or Chromium. Returns false if
    /// the engine refused.
    fn start(&self, url: &str, webkit: bool) -> bool {
        if webkit {
            return webkit_tabs::start(
                self.tab,
                &self.view,
                url,
                self.private.as_deref(),
                self.profile,
            );
        }
        let context = self.private.as_ref().map(|p| &p.context);
        // Light in every appearance: a page with no background of its own is light.
        let background = tandem_ui_mac::model::page::CANVAS_ARGB;
        let events = events_for(self.tab);
        self.cover(url);
        let made =
            crate::profiles::create(&self.view, url, background, events, context, self.profile);
        let Some(page) = made else {
            tracing::error!(tab = %self.tab, "cef could not create a browser");
            crate::veils::detach(self.tab);
            return false;
        };
        self.adopt(page);
        true
    }

    /// Puts the tab's browser, set aside when it unloaded, back in the view.
    /// Chromium loads `url`, the entry it was on, again with its history.
    fn resume(&self, kept: tandem_engine_cef::embed::SetAside, url: &str) {
        self.cover(url);
        self.adopt(kept.return_to(&self.view));
        tracing::info!(tab = %self.tab, "unloaded tab back with its history");
    }

    /// Covers the view with the page sheet, and a picture where one is kept,
    /// until the page paints.
    fn cover(&self, url: &str) {
        // The page sheet covers the browser until its first page commits.
        // A page that loads again scrolled down would jump from a picture of its
        // top, so only a page that opens at its top shows one.
        let picture = || {
            if self.private.is_some() {
                return None;
            }
            // The tab's own picture shows it as it was left, scrolled or not.
            if let Some(own) = crate::picture_book::tab_picture(self.profile, self.tab, &self.view)
            {
                return Some(own);
            }
            if crate::places::scrolled(self.tab) {
                return None;
            }
            let shown: Vec<TabId> = lock(&self.shown).iter().copied().collect();
            let sized = shown.into_iter().find_map(crate::picture_book::view_of)?;
            crate::picture_book::picture_for(self.profile, url, &sized)
        };
        crate::veils::cover(self.tab, &self.view, self.view.mtm(), picture);
    }

    /// Wires the tab's new or returning browser to everything that serves it.
    fn adopt(&self, page: EmbeddedBrowser) {
        let id = self.tab;
        // Pinned tabs and Essentials are start points. Asked at each click, so a tab
        // pinned or unpinned later answers for what it is then.
        page.keep_start_page(Arc::new(move |url: &str| {
            super::with_tab(id, |chrome| {
                // A streaming site opens beside this page, which keeps its history.
                chrome.opens_link_in_new_tab(id, url) || webkit_tabs::moves_there(chrome, id, url)
            })
            .unwrap_or(false)
        }));
        // Private windows keep no picture of their pages.
        if self.private.is_none() {
            crate::picture_book::attach(id, self.profile, self.view.clone(), page.handle());
            crate::ghost_history::attach(id, self.profile, self.view.clone(), page.handle());
        }
        page.with_live(move |live| {
            crate::veils::browser_arrived(id);
            page_tools::set_tools(id, live.tools());
            problems::set_browser(id, live.clone());
            protected_media::set_browser(id, live.clone());
            crate::passwords::set_browser(id, live.clone());
            access_off::set_browser(id, live.clone());
            crate::tailor_review::set_browser(id, live.clone());
            passkeys::track(live.id(), id);
        });
        self.pages.borrow_mut().insert(id, page);
    }

    /// Attaches what serves the tab's page beside its engine.
    fn serve(&self, webkit: bool) {
        if !webkit {
            page_tools::attach(self.tab, &self.view, self.view.mtm());
        }
        let again = self.clone();
        problems::attach(
            self.tab,
            &self.view,
            Rc::new(move |url: &str| again.restart(url)),
        );
    }

    /// Replaces the tab's page with a new one loading `url`, in the engine that suits
    /// it. The old page closes, and with it the process it was stuck on. History
    /// starts over.
    fn restart(&self, url: &str) {
        let (webkit, muted) = super::with_tab(self.tab, |chrome| {
            let muted = chrome
                .browser()
                .and_then(|b| b.tab(self.tab).map(|tab| tab.audio.muted));
            (
                webkit_tabs::moves_there(chrome, self.tab, url),
                muted.unwrap_or(false),
            )
        })
        .unwrap_or_default();
        let was_webkit = webkit_tabs::close(self.tab);
        let old = self.pages.borrow_mut().remove(&self.tab);
        if let Some(old) = old {
            old.discard();
        }
        let moved = webkit || was_webkit;
        if moved {
            detach_services(self.tab);
        }
        if !self.start(url, webkit) {
            return;
        }
        // Before the page shows, so a muted tab stays silent.
        if webkit {
            webkit_tabs::with(self.tab, |page| page.set_muted(muted));
        } else if let Some(page) = self.pages.borrow().get(&self.tab) {
            page.with_live(move |live| live.set_audio_muted(muted));
        }
        if moved {
            self.serve(webkit);
        }
        if !lock(&self.shown).contains(&self.tab) {
            return;
        }
        if webkit {
            webkit_tabs::shown(self.tab);
        } else if let Some(page) = self.pages.borrow().get(&self.tab) {
            page.with_live(|live| {
                live.set_hidden(false);
                live.focus();
            });
        }
    }
}

impl ContentSource for CefContent {
    fn view_for_tab(
        &mut self,
        tab: &Tab,
        profile: Option<SessionId>,
        mtm: MainThreadMarker,
    ) -> Retained<NSView> {
        // The chrome resizes this view to fill the content area. CEF's own view
        // follows it through autoresizing.
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1024.0, 768.0));
        let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
        view.setAutoresizesSubviews(true);
        if self.kind.is_private() && self.private.is_none() {
            // Never fall back to the shared profile for a private tab.
            return view;
        }
        let start = PageStart {
            pages: Rc::clone(&self.pages),
            view: view.clone(),
            tab: tab.id,
            private: self.private.clone(),
            profile,
            shown: Arc::clone(&self.shown),
        };
        if let Some(kept) = super::set_aside::take(tab.id) {
            // Before the page resumes: its tools arrive during the resume.
            start.serve(false);
            start.resume(kept, url_of(tab));
            let shown = lock(&self.shown).contains(&tab.id);
            crate::picture_book::shown(tab.id, shown);
            crate::ghost_history::shown(tab.id, shown);
            // Chromium puts the page back where it was itself.
            drop(crate::places::take(tab.id));
        } else if webkit_tabs::takes(tab) {
            if start.start(url_of(tab), true) {
                // Unlike a Chromium tab, it comes back from an unload as a new page.
                self.set_muted(tab.id, tab.audio.muted);
                start.serve(true);
            }
        } else if start.start(url_of(tab), false) {
            let shown = lock(&self.shown).contains(&tab.id);
            crate::picture_book::shown(tab.id, shown);
            crate::ghost_history::shown(tab.id, shown);
            // A tab that unloaded comes back where the human left it.
            if let Some(place) = crate::places::take(tab.id) {
                self.with_page(tab.id, move |page| page.return_to(place));
            }
            start.serve(false);
        }
        view
    }

    fn view_for_panel(
        &mut self,
        tab: &Tab,
        mobile: bool,
        mtm: MainThreadMarker,
    ) -> Retained<NSView> {
        if !mobile {
            return self.view_for_tab(tab, None, mtm);
        }
        // The phone user agent must be set before the first request, so the page
        // starts blank and loads its URL once the agent is set.
        let blank = Tab {
            url: String::new(),
            ..tab.clone()
        };
        let view = self.view_for_tab(&blank, None, mtm);
        let url = url_of(tab).to_owned();
        self.with_page(tab.id, move |page| {
            page.set_mobile_user_agent(true);
            page.load(&url);
        });
        view
    }

    fn set_mobile(&mut self, tab: TabId, mobile: bool) {
        self.with_page(tab, move |page| {
            page.set_mobile_user_agent(mobile);
            page.reload();
        });
    }

    fn warm(&mut self, origin: &str, connect: bool, profile: Option<SessionId>) {
        if self.kind.is_private() {
            return;
        }
        let private = self.private.as_ref().map(|p| &p.context);
        crate::profiles::warm(origin, connect, private, profile);
    }

    fn intent(&mut self, url: &str, profile: Option<SessionId>) {
        if !self.kind.is_private() {
            crate::picture_book::prefetch(profile, url, None);
        }
    }

    fn may_load_ahead(&self) -> bool {
        let pressure = tandem_memory::pressure();
        let low_power = objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled();
        if pressure != tandem_memory::Pressure::Normal || low_power {
            tracing::debug!(?pressure, low_power, "no loading ahead now");
            return false;
        }
        true
    }

    fn view_ahead(
        &mut self,
        tab: &Tab,
        profile: Option<SessionId>,
        mtm: MainThreadMarker,
    ) -> Retained<NSView> {
        // A WebKit page loads when it is first shown, so it never plays ahead.
        if webkit_tabs::takes(tab) {
            return self.view_for_tab(tab, profile, mtm);
        }
        // A tab that kept its browser loads its own entry again, history and all.
        if super::set_aside::holds(tab.id) {
            if !self.kind.is_private() {
                super::served::ahead_from_command_bar(tab.id);
            }
            return self.view_for_tab(tab, profile, mtm);
        }
        // Its first request must already say it loads ahead, so the page starts
        // blank and loads its URL once it is held.
        let blank = Tab {
            url: String::new(),
            ..tab.clone()
        };
        let view = self.view_for_tab(&blank, profile, mtm);
        if !self.kind.is_private() {
            super::served::ahead_from_command_bar(tab.id);
        }
        let (id, url) = (tab.id, url_of(tab).to_owned());
        let refused: tandem_engine_cef::ahead::Refused = Arc::new(move |_| {
            post_to_ui(move || {
                super::with_tab(id, |chrome| chrome.ahead_refused(id));
            });
        });
        self.with_page(id, move |page| page.load_ahead(&url, refused));
        view
    }

    fn ahead_opened(&mut self, tab: TabId) {
        self.with_page(tab, LiveBrowser::end_ahead);
    }

    fn loading_ahead(&mut self, tab: TabId) {
        if !self.kind.is_private() {
            super::served::ahead_on_hover(tab);
        }
    }

    fn navigate(&mut self, tab: &Tab) {
        let url = url_of(tab).to_owned();
        let (id, webkit) = (tab.id, webkit_tabs::takes(tab));
        if webkit != webkit_tabs::holds(id) {
            // The other engine's page. Posted: choosing it asks the chrome about the tab.
            post_to_ui(move || problems::start_over(id, &url));
            return;
        }
        if webkit {
            webkit_tabs::load(id, &url);
            return;
        }
        // Covered now, in the frame of the input, not when the page event comes.
        crate::veils::navigating(tab.id, &url);
        self.with_page(tab.id, move |page| page.load(&url));
    }

    fn tab_closed(&mut self, tab: TabId) {
        webkit_tabs::forget(tab);
        crate::places::forget(tab);
        crate::last_frames::forget(tab);
        crate::picture_book::forget_tab(tab);
        super::reloads::closed(tab);
        super::served::closed(tab);
        self.drop_page(tab);
    }

    fn tab_unloaded(&mut self, tab: TabId, reason: UnloadReason) {
        // The tab keeps its place, for when it loads again.
        if !self.kind.is_private() {
            super::reloads::unloaded(tab, reason);
        }
        super::served::closed(tab);
        if reason == UnloadReason::Profile {
            // It loads again in another profile: its picture belongs to this one.
            crate::last_frames::forget(tab);
            crate::picture_book::forget_tab(tab);
        }
        // Private windows close their browsers, so nothing outlives the session.
        let keep = reason != UnloadReason::Profile && !self.kind.is_private();
        if keep {
            webkit_tabs::save(tab);
        }
        let view = crate::veils::view_of(tab);
        if reason == UnloadReason::Away {
            // Chromium discards only a hidden page, and this one may be in front.
            self.with_page(tab, |page| page.set_hidden(true));
        }
        if !(keep && self.set_page_aside(tab)) {
            self.drop_page(tab);
        }
        if reason == UnloadReason::Away
            && let Some(view) = view.filter(|v| v.window().is_some())
        {
            crate::veils::rest(tab, &view);
        }
    }

    fn ask_before_unload(&mut self, tab: TabId) {
        crate::last_frames::forget(tab);
        if self.kind.is_private() {
            return;
        }
        if let Some(page) = self.pages.borrow().get(&tab) {
            page.with_live(LiveBrowser::ask_place);
            page.capture_shown(move |frame| {
                if let Some(frame) = frame {
                    crate::last_frames::keep(tab, frame.jpeg, &frame.url);
                }
            });
        }
    }

    fn tab_shown(&mut self, tab: TabId) {
        super::relief::front::page_activity();
        if !self.kind.is_private() {
            super::reloads::shown(tab);
            super::served::shown(tab);
        }
        lock(&self.shown).insert(tab);
        if webkit_tabs::shown(tab) {
            return;
        }
        crate::picture_book::shown(tab, true);
        crate::ghost_history::shown(tab, true);
        // TANDEM_LIVE_TAB_FRAME: cover a loaded tab with its last frame until it
        // draws, in case Chromium dropped its frame on the GPU.
        if tandem_core::flags::LIVE_TAB_FRAME.is_on() && self.pages.borrow().contains_key(&tab) {
            crate::veils::cover_shown(tab);
        }
        crate::last_frames::forget(tab);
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
        if !self.kind.is_private() {
            super::reloads::hidden(tab);
        }
        lock(&self.shown).remove(&tab);
        crate::picture_book::shown(tab, false);
        crate::ghost_history::shown(tab, false);
        // Private windows keep no picture of their pages.
        if !self.kind.is_private() {
            if let Some(page) = self.pages.borrow().get(&tab) {
                // One may be left from `ask_before_unload`.
                crate::last_frames::forget(tab);
                page.with_live(LiveBrowser::ask_place);
                // Keep the frame on screen now, in case the tab unloads.
                let (shown, again) = (Arc::clone(&self.shown), Arc::clone(&self.shown));
                page.hide_after_capture(
                    move || !lock(&shown).contains(&tab),
                    move |frame| {
                        let Some(frame) = frame else { return };
                        crate::picture_book::taken(tab, &frame);
                        crate::ghost_history::hidden_with(tab, &frame);
                        // Shown again meanwhile: the tab is live, keep no last frame.
                        if lock(&again).contains(&tab) {
                            return;
                        }
                        // With one live page, the frame goes to disk, not memory.
                        let on_disk = tandem_core::flags::ONE_LIVE_PAGE.is_on()
                            && crate::picture_book::keep_tab(tab, &frame);
                        if !on_disk {
                            crate::last_frames::keep(tab, frame.jpeg, &frame.url);
                        }
                    },
                );
            }
            return;
        }
        self.with_page(tab, |page| {
            // Read now, while the page is alive: it may unload while hidden.
            page.ask_place();
            page.set_hidden(true);
        });
    }

    fn ask_page_color(&mut self, tab: TabId, point: PagePoint) {
        let point = EdgePoint {
            x: point.x,
            y: point.y,
            height: point.height,
        };
        let canvas = tandem_ui_mac::model::page::CANVAS_ARGB;
        if webkit_tabs::ask_page_color(tab, point, canvas) {
            return;
        }
        self.with_page(tab, move |page| page.ask_edge_color(point, canvas));
    }

    fn page_input(&mut self, tab: TabId) {
        crate::veils::touched(tab);
    }

    fn history_cleared(&mut self) {
        crate::last_frames::forget_all("history cleared");
        crate::picture_book::forget_all("history cleared");
        crate::ghost_history::forget_all("history cleared");
    }

    fn find(&mut self, tab: TabId, request: &FindRequest) {
        let FindRequest {
            query,
            forward,
            find_next,
        } = request.clone();
        if webkit_tabs::with(tab, |page| page.find(&query, forward)) {
            return;
        }
        self.with_page(tab, move |page| page.find(&query, forward, find_next));
    }

    fn stop_finding(&mut self, tab: TabId) {
        self.with_page(tab, LiveBrowser::stop_finding);
    }

    fn set_muted(&mut self, tab: TabId, muted: bool) {
        webkit_tabs::with(tab, |page| page.set_muted(muted));
        self.with_page(tab, move |page| page.set_audio_muted(muted));
    }

    fn exit_fullscreen(&mut self, tab: TabId) {
        webkit_tabs::with(tab, tandem_webkit::WebPage::exit_fullscreen);
        self.with_page(tab, LiveBrowser::exit_fullscreen);
    }

    fn show_pip(&mut self, tab: TabId, letterbox: u32) {
        if webkit_tabs::with(tab, |page| page.run(&pip::show_script(letterbox))) {
            return;
        }
        self.with_page(tab, move |page| page.show_picture_in_picture(letterbox));
    }

    fn refuse_pip(&mut self, tab: TabId) {
        if webkit_tabs::with(tab, |page| page.run(&pip::refuse_script())) {
            return;
        }
        self.with_page(tab, LiveBrowser::refuse_picture_in_picture);
    }

    fn leave_pip(&mut self, tab: TabId, pause: bool) {
        if webkit_tabs::with(tab, |page| page.run(&pip::leave_script(pause))) {
            return;
        }
        self.with_page(tab, move |page| page.leave_picture_in_picture(pause));
    }

    fn show_scrollbars(&mut self, tab: TabId, on: bool) {
        if webkit_tabs::with(tab, |page| page.run(&pip::scrollbars_script(on))) {
            return;
        }
        self.with_page(tab, move |page| page.show_scrollbars(on));
    }

    fn enter_pip(&mut self, tab: TabId) {
        self.with_page(tab, LiveBrowser::enter_picture_in_picture);
    }

    fn pip_document_view(&self, tab: TabId) -> Option<Retained<NSView>> {
        webkit_tabs::document_view(tab)
            .or_else(|| self.pages.borrow().get(&tab)?.picture_in_picture_document())
    }

    fn close_pip_document(&mut self, tab: TabId) {
        if webkit_tabs::with(tab, tandem_webkit::WebPage::close_document) {
            return;
        }
        self.with_page(tab, LiveBrowser::close_picture_in_picture_document);
    }

    fn toggle_pip(&mut self, tab: TabId) {
        if webkit_tabs::with(tab, |page| page.run(&pip::toggle_script())) {
            return;
        }
        self.with_page(tab, LiveBrowser::toggle_picture_in_picture_playback);
    }

    fn control_track(
        &mut self,
        tab: TabId,
        action: tandem_ui_mac::model::music_player::TrackAction,
    ) {
        webkit_tabs::control_track(tab, action);
    }

    fn page_command(&mut self, tab: TabId, command: Command) {
        if webkit_tabs::command(tab, command) {
            return;
        }
        if !self.pages.borrow().contains_key(&tab) {
            return;
        }
        match command {
            Command::Back => {
                crate::ghost_history::stepping(tab, false);
                self.with_page(tab, LiveBrowser::back);
            }
            Command::Forward => {
                crate::ghost_history::stepping(tab, true);
                self.with_page(tab, LiveBrowser::forward);
            }
            Command::Reload => self.with_page(tab, LiveBrowser::reload),
            Command::Stop => self.with_page(tab, LiveBrowser::stop),
            Command::ReloadWithoutTailors => {
                self.with_page(tab, LiveBrowser::reload_without_tailors);
            }
            // Popped after this call returns, so the menu never runs inside chrome state.
            Command::TailorsMenu => {
                post_to_ui(move || crate::tailor_menu::show(tab));
            }
            // Zoom and the other tools wait for the browser like everything else.
            other => self.with_page(tab, move |_| page_tools::command(tab, other)),
        }
    }

    fn control_changed(&mut self, tab: TabId, control: &Control) {
        self.reporter.report(tab, control);
    }

    fn answer_approval(&mut self, tab: TabId, answer: Answer) {
        self.reporter.answer(tab, answer);
    }

    fn cancel_download(&mut self, id: DownloadId) {
        cancel_download(id.0);
    }

    fn tab_renderer(&self, tab: TabId) -> Option<i32> {
        self.pages.borrow().get(&tab)?.renderer()
    }

    fn must_stay_live(&self, tab: TabId) -> bool {
        // A page that did not answer may hold anything, and one with no picture
        // would come back to the sheet.
        let picture = crate::last_frames::has(tab) || crate::picture_book::has_tab_picture(tab);
        !self.is_quiet(tab) || !picture
    }

    fn holds_work(&self, tab: TabId) -> bool {
        // A private tab would lose its history, and a page that did not answer may
        // hold anything. A streaming site's WebKit page is never asked, so it stays.
        self.kind.is_private() || crate::devtools::is_open(tab) || !self.is_quiet(tab)
    }

    fn site_blocking(&self, tab: &Tab) -> Option<bool> {
        // Nothing is blocked in WebKit, so there is nothing to turn on or off.
        if webkit_tabs::takes(tab) || webkit_tabs::holds(tab.id) {
            return None;
        }
        crate::blocking::site_blocking(&tab.url, self.private.is_some())
    }

    fn set_site_blocking(&mut self, tab: &Tab, on: bool) {
        crate::blocking::set_site_blocking(&tab.url, self.private.is_some(), on);
        self.page_command(tab.id, Command::Reload);
    }
}
