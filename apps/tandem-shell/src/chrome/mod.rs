//! The integrated macOS browser: the native chrome with a CEF browser in each tab.
//!
//! Everything here runs on the main thread, which is CEF's UI thread on macOS.
//! The windows live in a thread local so page events, posted back to the UI thread,
//! can reach the window that holds their tab.
//!
//! All windows share one map of Chromium browsers, keyed by tab, so a tab dragged to
//! another window keeps its page. Private windows create their browsers in one shared
//! in-memory request context. It ends when the last private
//! window closes.

pub(crate) mod bench_day;
mod content;
mod daily;
mod disk;
mod launch_tabs;
mod live;
mod pressure;
mod relief;
mod reloads;
mod report;
pub(crate) mod served;
mod set_aside;
pub(crate) mod sign_in;
pub(crate) mod webkit_tabs;

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use anyhow::Context as _;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use tandem_core::TabId;
use tandem_engine_cef::embed::post_to_ui;
use tandem_ui_mac::mac::{BrowserChrome, BrowserWindows, ContentSource};
use tandem_ui_mac::model::{SavedSession, WindowKind};
use tandem_ui_mac::store::{self, SessionStore};

use crate::control::ControlReporter;

pub(crate) use launch_tabs::open_launch_urls;

use self::content::{CefContent, Pages, PrivateSession};

/// Name of the first space in a new profile.
const FIRST_SPACE: &str = "Personal";

thread_local! {
    /// Every browser window. Set once CEF is ready.
    static WINDOWS: RefCell<Option<Rc<BrowserWindows>>> = const { RefCell::new(None) };
    /// Every tab's browser, across windows. Set with the windows.
    static PAGES: RefCell<Option<Pages>> = const { RefCell::new(None) };
    /// The session file every normal window saves to, kept to flush it on quit.
    static SESSION: RefCell<Option<Rc<SessionStore>>> = const { RefCell::new(None) };
    /// The history writer every normal window shares, kept to flush it on quit.
    static HISTORY: RefCell<Option<Arc<tandem_history::HistoryWriter>>> =
        const { RefCell::new(None) };
}

/// Opens the browser window. Call on the main thread from CEF's ready hook.
///
/// Restores the last session from the profile, and opens `url` in a new tab when
/// given. A fresh profile opens no tab: the first-run welcome shows on the page
/// sheet and brings the sidebar out, then the command bar opens. Only the active tab loads now;
/// the chrome asks for a page view the first time each other tab is shown.
/// `reporter` tells the broker when the human takes over or hands back an agent's tab.
pub(crate) fn open(url: Option<&str>, reporter: ControlReporter) -> anyhow::Result<()> {
    let mtm = MainThreadMarker::new().context("the chrome must run on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let profile = tandem_core::paths::default_profile_dir();
    let agents_reporter = reporter.clone();
    let restore_began = std::time::Instant::now();
    let read = crate::launch::step("startup session read", || store::read(&profile));
    crate::reliability::session_read(&read);
    let saved = read.value;
    let restoring = saved.is_some();
    // Before any page loads, so no profile is open while its folder goes.
    let dropped = saved
        .as_ref()
        .map(SavedSession::profiles_to_delete)
        .unwrap_or_default();
    tandem_engine_cef::profile::delete_dropped(&dropped);
    webkit_tabs::delete_dropped(&profile, &dropped, mtm);
    let mut restored = crate::launch::step("startup session model", || {
        saved
            .as_ref()
            .map(SavedSession::restore_windows)
            .unwrap_or_default()
            .into_iter()
    });
    let (mut browser, sidebar) = restored
        .next()
        .unwrap_or_else(|| SavedSession::restore_or_first_run(None, FIRST_SPACE));
    // Windows after the first, each with its sidebar, opened once the first is up.
    let more_windows: Vec<_> = restored.collect();
    // Rebuilding the session is reading it, the model, and the window below.
    let mut restore_took = restore_began.elapsed();
    let restored_tabs = browser.tabs().count();
    let restored_spaces = browser.spaces().len();
    if let Some(url) = url {
        browser.open_tab(url, "");
    }

    let pages: Pages = Rc::default();
    PAGES.with(|p| *p.borrow_mut() = Some(Rc::clone(&pages)));
    let private: Rc<RefCell<Weak<PrivateSession>>> = Rc::default();
    let factory = Box::new(move |kind: WindowKind| -> Box<dyn ContentSource> {
        let private = match kind {
            WindowKind::Normal => None,
            WindowKind::Private => {
                let session = PrivateSession::shared(&private);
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

    // The picture book's index is read on its own thread, ready for the first page.
    crate::picture_book::open(&dropped);
    crate::history_swipe::start();
    let windows = Rc::new(BrowserWindows::new(mtm, FIRST_SPACE, factory));
    // History records normal windows only. A private window leaves no trace.
    // Writes run on the history writer's thread, so a commit never stalls input.
    let history = crate::launch::step("startup history", || {
        tandem_history::HistoryStore::open(&profile)
            .and_then(|store| tandem_history::HistoryWriter::start(Arc::new(store)))
    });
    match history {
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
    // Before the first window, which would else show in the system's theme for a moment.
    let settings = crate::launch::step("startup settings read", crate::settings::open);
    let first_tab = browser.active_tab().map(|tab| tab.id);
    let window_began = std::time::Instant::now();
    let chrome = crate::launch::step("startup window", || windows.open_with(browser))
        .context("opening the first window")?;
    restore_took += window_began.elapsed();
    if restoring {
        crate::launch::restored(restore_took, restored_tabs, restored_spaces);
    }
    crate::launch::first_window(first_tab);
    chrome.when_on_screen(crate::launch::window_on_screen);
    let session = crate::launch::step("startup session store", || SessionStore::start(&profile));
    match &session {
        Ok(store) => chrome.save_session_to(store.window(), Some(sidebar)),
        Err(error) => tracing::error!(%error, "the session will not be saved"),
    }
    // Draw the first frame now. The run loop has not started, and Chromium's
    // first tasks would run before an idle pass draws it. The menu bar and the
    // rest wait until the window is drawn.
    crate::launch::step("startup first draw", || chrome.draw_now());
    // After the draw: a window ordered above other apps before its first frame is
    // flushed makes macOS activate the app, even when launched not to.
    crate::unattended::bring_to_front(&app, chrome.window().as_deref());
    crate::unattended::minimize_from_env();
    chrome.schedule_type_probe();
    chrome.schedule_instant_driver();
    if let Ok(store) = session {
        restore_more_windows(&windows, &store, more_windows);
        save_new_windows(&windows, &store);
        SESSION.with(|s| *s.borrow_mut() = Some(store));
    }
    drop(chrome);
    crate::launch::step("startup menu", || windows.install_menu(&app));
    tracing::info!("browser window open");
    crate::agent_center::install(mtm, agents_reporter);
    crate::launch::step("startup settings", || {
        crate::settings::install(mtm, settings);
    });
    tandem_ui_mac::mac::probe::schedule_from_env();
    install_quit();
    Ok(())
}

/// Makes Cmd+Q look immediate. The moment quitting starts, before Chromium is
/// asked to close anything: hide every window, save the session and history, then
/// close the windows so their pages can go. Chromium shuts down out of sight.
fn install_quit() {
    tandem_engine_cef::runtime::on_quit(|| {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        tandem_ui_mac::mac::hide_for_quit(&NSApplication::sharedApplication(mtm));
        let started = std::time::Instant::now();
        session_quitting();
        flush_session();
        tracing::info!(
            flush_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            "session and history saved for quit"
        );
        crate::responsiveness::flush();
        if let Some(windows) = windows() {
            report::sample_on_quit(&windows);
            windows.close_all_for_quit();
        }
    });
}

/// Opens the windows after the first that the session saved, in order and
/// behind it, each saving to `store` from the start.
fn restore_more_windows(
    windows: &BrowserWindows,
    store: &Rc<SessionStore>,
    saved: Vec<(tandem_ui_mac::model::Browser, tandem_ui_mac::model::Sidebar)>,
) {
    for (browser, sidebar) in saved {
        match windows.open_behind(browser) {
            Some(chrome) => chrome.save_session_to(store.window(), Some(sidebar)),
            None => tracing::warn!("a saved window did not open"),
        }
    }
}

/// Saves every normal window the human opens from now on, beside the restored ones.
fn save_new_windows(windows: &BrowserWindows, store: &Rc<SessionStore>) {
    let store = Rc::clone(store);
    windows.on_open(move |chrome| {
        if !chrome.kind().is_private() {
            chrome.save_session_to(store.window(), None);
        }
    });
}

/// Call as quitting starts: windows that close from now on stay in the session.
pub(crate) fn session_quitting() {
    SESSION.with(|s| {
        if let Some(store) = s.borrow().as_ref() {
            store.quitting();
        }
    });
}

/// Writes any pending session change and queued history. Runs when quitting starts,
/// and again after the run loop ends in case anything changed while pages closed.
pub(crate) fn flush_session() {
    SESSION.with(|s| {
        if let Some(store) = s.borrow().as_ref() {
            store.flush();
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

/// Checks every window for idle tabs once a minute, for as long as the app runs,
/// and under memory pressure unloads the largest hidden ones. See [`pressure`].
/// Then checks the live counts. See [`live`]. Once tandem has been in the background
/// for a while, it frees Chromium's caches. See [`relief`]. Now and then it also sends a
/// resource sample. See [`report`]. With it, it writes down how responsive tandem was,
/// from the timer thread. See [`crate::responsiveness`].
/// The timer thread only reads memory for the sample, and posts the rest to the
/// main thread, which does the work.
pub(crate) fn start_unloader() {
    relief::front::start();
    let spawned = std::thread::Builder::new()
        .name("tandem-tab-unloader".to_owned())
        .spawn(|| {
            let every = bench_day::check_every(UNLOAD_CHECK);
            for minute in 1.. {
                std::thread::sleep(every);
                if report::sample_due(minute) {
                    crate::responsiveness::flush();
                }
                let sample = (report::sample_due(minute) && tandem_telemetry::usage_allowed())
                    .then(report::memory);
                let squeeze = pressure::read();
                if let Some(system) = tandem_memory::system::system() {
                    tandem_memory::feel::minute(&system);
                }
                let posted = post_to_ui(move || {
                    if let Some(windows) = windows() {
                        let unloaded = unload_idle(&windows);
                        let squeezed = pressure::relieve(&windows, squeeze.as_ref());
                        live::after_unload(unloaded, squeezed);
                        crate::last_frames::expire();
                        crate::veils::expire_resting();
                        crate::picture_book::expire();
                        crate::ghost_history::expire();
                        live::check(&windows);
                        relief::check(minute);
                        if let Some(memory) = sample {
                            report::sample(&windows, memory);
                        }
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
    if tandem_core::flags::ONE_LIVE_PAGE.is_on() {
        start_soon_unloader();
    }
}

/// Unloads the tabs due in every window, for the human's time away too.
fn unload_idle(windows: &BrowserWindows) -> tandem_ui_mac::model::Unloaded {
    let active = relief::is_active();
    let mut unloaded = tandem_ui_mac::model::Unloaded::default();
    windows.each(|chrome| unloaded += chrome.unload_idle_tabs(active));
    unloaded
}

/// How often to look for quiet tabs with `TANDEM_ONE_LIVE_PAGE`. A tab may unload
/// up to this long after its 120 s.
const SOON_CHECK: std::time::Duration = std::time::Duration::from_secs(5);

/// With `TANDEM_ONE_LIVE_PAGE`, checks every window for quiet tabs to unload every
/// few seconds, between the minute checks. See
/// [`tandem_ui_mac::model::IdleTabs::due_soon`].
fn start_soon_unloader() {
    let spawned = std::thread::Builder::new()
        .name("tandem-soon-unloader".to_owned())
        .spawn(|| {
            let every = bench_day::check_every(SOON_CHECK);
            loop {
                std::thread::sleep(every);
                let posted = post_to_ui(|| {
                    if let Some(windows) = windows() {
                        live::after_unload(unload_idle(&windows), 0);
                    }
                });
                if !posted {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "quiet tabs will not unload soon");
    }
}

/// Loads `url` in a tab's page, as following a link does.
pub(super) fn load_in_tab(tab: TabId, url: String) {
    PAGES.with(|p| {
        if let Some(pages) = p.borrow().as_ref()
            && let Some(page) = pages.borrow().get(&tab)
        {
            page.with_live(move |live| live.load(&url));
        }
    });
}

/// The windows, if the chrome is up.
pub(super) fn windows() -> Option<Rc<BrowserWindows>> {
    WINDOWS.with(|w| w.borrow().clone())
}

/// Brings the tab of `browser` back on screen if a prompt over its page would hide
/// behind the picture in picture window the page opened. Runs soon, outside the CEF
/// callback that asked.
pub(crate) fn reveal_prompt(browser: i32) {
    post_to_ui(move || {
        let tab = PAGES.with(|p| {
            let pages = p.borrow();
            let pages = pages.as_ref()?.borrow();
            pages
                .iter()
                .find(|(_, page)| page.id() == Some(browser))
                .map(|(tab, _)| *tab)
        });
        if let (Some(tab), Some(windows)) = (tab, windows()) {
            windows.with_tab(tab, |chrome| chrome.reveal_prompt(tab));
        }
    });
}

/// Opens an agent's tab under the broker's ID, in the agent group of the normal
/// window the human used last, and returns its browser for the agent to drive.
/// `None` if the chrome is not up or the page could not be made.
pub(crate) fn open_agent_tab(
    tab: TabId,
    agent: &str,
) -> Option<tandem_engine_cef::embed::BrowserHandle> {
    if !windows()?.open_agent_tab(tab, agent, "about:blank") {
        tracing::warn!(%tab, "no window could hold the agent tab");
        return None;
    }
    let browser = PAGES.with(|p| {
        let pages = p.borrow();
        pages.as_ref()?.borrow().get(&tab).map(|page| page.handle())
    });
    if browser.is_none() {
        tracing::warn!(%tab, "the agent tab has no page");
    }
    browser
}

/// The human's tabs no agent holds, in normal windows only. A private window's tabs
/// are never offered, nor those in WebKit, which agents cannot drive.
pub(crate) fn human_tabs() -> Vec<tandem_core::HumanTab> {
    let mut tabs = Vec::new();
    if let Some(windows) = windows() {
        windows.each(|chrome| {
            if !chrome.kind().is_private() {
                tabs.extend(chrome.human_tabs());
            }
        });
    }
    tabs.retain(|tab| !webkit_tabs::holds(tab.id) && !webkit_tabs::is_for(&tab.url));
    tabs
}

/// Hands one of the human's tabs in a normal window to an agent, and returns its
/// browser for the agent to drive. `None` if it is not a free tab in a normal window.
pub(crate) fn take_human_tab(
    tab: TabId,
    agent: &str,
) -> Option<tandem_engine_cef::embed::BrowserHandle> {
    let windows = windows()?;
    if windows.kind_of_tab(tab)?.is_private() {
        tracing::info!(%tab, "private tabs are never taken");
        return None;
    }
    if !windows.with_tab(tab, |chrome| chrome.take_for_agent(tab, agent))? {
        return None;
    }
    // An agent's page is not the human's wait: forget anything loaded ahead.
    served::closed(tab);
    let browser = PAGES.with(|p| {
        let pages = p.borrow();
        pages.as_ref()?.borrow().get(&tab).map(|page| page.handle())
    });
    if browser.is_none() {
        tracing::warn!(%tab, "the taken tab has no page. giving it back");
        windows.with_tab(tab, |chrome| chrome.give_back(tab));
    }
    browser
}

/// Gives a tab an agent took back to the human, in whichever window holds it.
pub(crate) fn give_back(tab: TabId) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.give_back(tab));
    }
}

/// Shows who controls an agent's tab, as the broker reports it, in whichever window
/// holds it.
pub(crate) fn set_control(tab: TabId, control: tandem_core::Control) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.set_agent_control(tab, control));
    }
}

/// Shows what an agent says it is doing on its tab's panel, in whichever window
/// holds it.
pub(crate) fn set_agent_task(tab: TabId, task: &str) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.set_agent_task(tab, task));
    }
}

/// Adds a step an agent took to its tab's trail, in whichever window holds it.
pub(crate) fn agent_step(tab: TabId, step: tandem_core::trail::Step) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.agent_step(tab, step));
    }
}

/// Adds a picture of an agent's tab after a step to its replay, in whichever
/// window holds the tab.
pub(crate) fn agent_frame(tab: TabId, frame: tandem_core::trail::Frame) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.agent_frame(tab, frame));
    }
}

/// The agent let go of a tab it opened, as when it disconnects. The tab stays open,
/// done, and is the human's, in whichever window holds it.
pub(crate) fn agent_done(tab: TabId) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.agent_done(tab));
    }
}

/// Closes an agent's tab in whichever window holds it.
pub(crate) fn close_agent_tab(tab: TabId) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.close_agent_tab(tab));
    }
}

/// Opens a tab tandem needs for itself, such as the account sign-in, in the normal
/// window the human used last, and brings that window forward.
pub(crate) fn open_own_tab(url: &str) -> Option<TabId> {
    let windows = windows()?;
    let chrome = windows.most_recent_normal()?;
    let tab = chrome.open_tab(url)?;
    chrome.show();
    Some(tab)
}

/// Brings back a tab [`open_own_tab`] opened: selects it and shows its window.
/// False when it is closed.
pub(crate) fn show_own_tab(tab: TabId) -> bool {
    with_tab(tab, |chrome| {
        let shown = chrome.select_tab(tab);
        if shown {
            chrome.show();
        }
        shown
    })
    .unwrap_or(false)
}

/// Closes a tab [`open_own_tab`] opened, in whichever window holds it.
pub(crate) fn close_own_tab(tab: TabId) {
    if let Some(windows) = windows() {
        windows.with_tab(tab, |chrome| chrome.close_tab(tab));
    }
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

/// tandem came in front, or another app did, so a video or call can float.
pub(crate) fn app_in_front(front: bool) {
    if let Some(windows) = windows() {
        windows.app_in_front(front);
    }
}

/// Opens links from other apps, such as one clicked in Slack or Mail, as the
/// settings say. A link a rule covers opens as a tab in the rule's space, in whichever
/// normal window has it. Any other opens in a quick window over the normal window used
/// last, or as a tab. With no normal window open, those open as tabs in a new one.
pub(crate) fn open_links_from_apps(urls: &[String], links: &tandem_settings::LinkSettings) {
    let Some(windows) = windows() else { return };
    let urls: Vec<String> = urls
        .iter()
        .filter(|url| !open_by_rule(&windows, url, &links.rules))
        .cloned()
        .collect();
    if urls.is_empty() {
        return;
    }
    let urls = urls.as_slice();
    let how = links.from_other_apps;
    let home = windows.most_recent_normal();
    match (how, home) {
        (tandem_settings::OtherAppLinks::QuickWindow, Some(home)) => {
            for url in urls {
                if home.open_quick_link(url, true).is_none() {
                    tracing::warn!("no quick window. opening the link as a tab");
                    home.open_tab(url);
                    home.show();
                }
            }
        }
        _ => open_urls(urls),
    }
}

/// Opens `url` in the space its link rule names, if one covers it and its space is in
/// an open window. False leaves the link to the caller.
fn open_by_rule(windows: &BrowserWindows, url: &str, rules: &tandem_settings::LinkRules) -> bool {
    let Some(space) = rules.space_for(url, |key| windows.with_space(key).is_some()) else {
        return false;
    };
    let Some(chrome) = windows.with_space(space) else {
        return false;
    };
    let Some(tab) = chrome.open_in_space(space, url) else {
        return false;
    };
    chrome.show();
    tracing::info!(%tab, "link from another app opened by a rule");
    true
}

/// The spaces a link rule can name.
pub(crate) fn link_spaces() -> Vec<tandem_ui_mac::model::link_rules::LinkSpace> {
    windows().map(|w| w.link_spaces()).unwrap_or_default()
}

/// Keeps each link rule a window makes.
pub(crate) fn on_link_rule(f: impl Fn(tandem_settings::LinkSite, tandem_core::SpaceKey) + 'static) {
    if let Some(windows) = windows() {
        windows.on_link_rule(f);
    }
}

/// How the welcome reaches the normal window the human used last, if one is open.
pub(crate) fn welcome_host() -> Option<tandem_ui_mac::mac::CoverHost> {
    windows()?
        .most_recent_normal()
        .map(|chrome| chrome.cover_host())
}

/// How settings reach the window the human used last, private or not. With no
/// window open, opens a normal one for them.
pub(crate) fn settings_host() -> Option<tandem_ui_mac::mac::CoverHost> {
    let windows = windows()?;
    if let Some(chrome) = windows.most_recent() {
        chrome.show();
        return Some(chrome.cover_host());
    }
    windows.open_window(WindowKind::Normal, None)?;
    let chrome = windows.most_recent_normal()?;
    chrome.show();
    Some(chrome.cover_host())
}

/// Tailors changed. Review cards and the Tailors pane of settings catch up.
pub(crate) fn tailors_changed() {
    crate::tailor_review::tailors_changed();
    crate::settings::refresh();
}

/// Runs `f` on every open window.
pub(crate) fn each_window(f: impl Fn(&BrowserChrome)) {
    if let Some(windows) = windows() {
        windows.each(f);
    }
}

/// The icon tandem already has for the site of `url`. Fetches nothing.
pub(crate) fn site_icon(url: &str) -> Option<Arc<[u8]>> {
    let found = RefCell::new(None);
    each_window(|chrome| {
        if found.borrow().is_none() {
            *found.borrow_mut() = chrome.site_icon(url);
        }
    });
    found.into_inner()
}

/// Runs `f` on every open window, and on every window that opens later.
pub(crate) fn with_every_window(f: impl Fn(&BrowserChrome) + 'static) {
    let Some(windows) = windows() else { return };
    windows.each(&f);
    windows.on_open(f);
}

/// The history writer every normal window shares, once the chrome is open.
pub(crate) fn history_writer() -> Option<Arc<tandem_history::HistoryWriter>> {
    HISTORY.with(|h| h.borrow().clone())
}

/// Keeps the web panels each time a window changes them.
pub(crate) fn on_panels_changed(f: impl Fn(tandem_settings::PanelSettings) + 'static) {
    if let Some(windows) = windows() {
        windows.on_panels_changed(f);
    }
}

/// Runs `f` on the window that holds `tab`, if it is open.
pub(crate) fn with_tab<R>(tab: TabId, f: impl FnOnce(&BrowserChrome) -> R) -> Option<R> {
    windows()?.with_tab(tab, f)
}

/// True when the human drives `tab` in `chrome`: it has no agent, or the human
/// controls it now.
pub(crate) fn human_drives(chrome: &BrowserChrome, tab: TabId) -> bool {
    chrome
        .browser()
        .and_then(|b| b.tab(tab).cloned())
        .is_some_and(|tab| {
            tab.agent
                .is_none_or(|a| a.control != tandem_core::Control::Agent)
        })
}
