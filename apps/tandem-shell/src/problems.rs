//! Failed loads, broken certificates, ended pages and hung pages in the visible tabs.
//!
//! Each tab registers its view here when it is made. When its page reports a
//! failure, a [`ProblemPage`] covers the view. The next page to commit clears it,
//! and a hung page that answers again clears its own. Everything runs on the main
//! thread.
//!
//! Only the tab with the problem is covered. Every other tab keeps its own browser,
//! and almost always its own renderer, so it keeps working.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use objc2::{MainThreadMarker, Message as _, rc::Retained};
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_engine_cef::embed::LiveBrowser;
use tandem_ui_mac::mac::ProblemPage;
use tandem_ui_mac::model::problem::{PageProblem, ProblemAction, ProblemKind};

use crate::chrome::webkit_tabs;

/// Replaces a tab's browser with a fresh one loading this URL, in the same view.
pub(crate) type Restart = Rc<dyn Fn(&str)>;

struct TabState {
    view: Retained<NSView>,
    /// None until the tab's browser arrives, and always for a tab in WebKit.
    browser: Option<LiveBrowser>,
    /// The page's last address, to reload after a crash.
    url: String,
    can_go_back: bool,
    /// What the tab shows now, if anything.
    problem: Option<(PageProblem, ProblemPage)>,
    /// Starts the tab over with a new browser, for a hung page Chromium cannot end.
    restart: Restart,
    /// The human chose to reload a hung page and its renderer is being ended. The
    /// next crash report is that, so the page loads again instead of explaining it.
    ending_hung: Option<String>,
    /// When the page last stopped responding, until the hang ends.
    hung_since: Option<std::time::Instant>,
}

thread_local! {
    static TABS: RefCell<HashMap<TabId, TabState>> = RefCell::new(HashMap::new());
}

fn with_tab<R>(tab: TabId, f: impl FnOnce(&mut TabState) -> R) -> Option<R> {
    TABS.with(|t| t.borrow_mut().get_mut(&tab).map(f))
}

/// Registers a tab's view, the one its browser fills, and how to start it over.
pub(crate) fn attach(tab: TabId, view: &NSView, restart: Restart) {
    TABS.with(|t| {
        t.borrow_mut().insert(
            tab,
            TabState {
                view: view.retain(),
                browser: None,
                url: String::new(),
                can_go_back: false,
                problem: None,
                restart,
                ending_hung: None,
                hung_since: None,
            },
        );
    });
}

/// Loads `url` in a new page, in the engine it opens in. A no-op for a tab with no page.
/// Call it outside a chrome update, which the choice of engine asks about the tab.
pub(crate) fn start_over(tab: TabId, url: &str) {
    if let Some(restart) = with_tab(tab, |t| Rc::clone(&t.restart)) {
        restart(url);
    }
}

/// The tab's browser arrived.
pub(crate) fn set_browser(tab: TabId, browser: LiveBrowser) {
    with_tab(tab, |t| t.browser = Some(browser));
}

/// Forgets a closed or unloaded tab, and removes its problem view.
pub(crate) fn detach(tab: TabId) {
    hang_ended(tab, "closed");
    let gone = TABS.with(|t| t.borrow_mut().remove(&tab));
    drop(gone);
}

/// The main frame moved.
pub(crate) fn address_changed(tab: TabId, url: &str) {
    with_tab(tab, |t| t.url = url.to_owned());
}

/// History changed, so Go back may now be offered or not.
pub(crate) fn history_changed(tab: TabId, can_go_back: bool) {
    with_tab(tab, |t| t.can_go_back = can_go_back);
}

/// A new page committed. It replaces whatever problem was shown.
///
/// A tab in WebKit calls it too when Go back uncovers the page it still has.
///
/// Loading state is not enough: Chromium loads its own error page after a failure,
/// which would clear the problem the moment it appeared.
pub(crate) fn load_started(tab: TabId) {
    let cleared = with_tab(tab, |t| t.problem.take()).flatten();
    drop(cleared);
}

/// The main frame failed to load `url` with a Chromium net error.
pub(crate) fn load_failed(tab: TabId, url: &str, code: i32) {
    let can_go_back = with_tab(tab, |t| t.can_go_back).unwrap_or(false);
    if let Some(mut problem) = PageProblem::load_failed(url, code, can_go_back) {
        if webkit_tabs::holds(tab) {
            problem = problem.without_visit_anyway();
        }
        // Only failures the human sees. Cancelled loads are not problems.
        tandem_telemetry::record(tandem_telemetry::Event::PageLoadFailed { code });
        show(tab, problem);
    }
}

/// The tab's page process ended with a CEF termination status.
pub(crate) fn crashed(tab: TabId, status: i32) {
    let Some((url, ended_on_purpose, browser)) = with_tab(tab, |t| {
        (t.url.clone(), t.ending_hung.take(), t.browser.clone())
    }) else {
        return;
    };
    if let (Some(url), Some(browser)) = (ended_on_purpose, browser) {
        tracing::info!(%tab, "hung page ended. loading it again");
        browser.load(&url);
        return;
    }
    tandem_telemetry::record(tandem_telemetry::Event::PageCrashed { status });
    show(tab, PageProblem::process_ended(&url, status));
}

/// The tab's page stopped responding. Covers it unless it already shows a problem,
/// such as the crash that follows.
pub(crate) fn unresponsive(tab: TabId) {
    let Some((url, busy)) = with_tab(tab, |t| {
        (
            t.url.clone(),
            t.problem.is_some() || t.ending_hung.is_some(),
        )
    }) else {
        return;
    };
    if !busy {
        with_tab(tab, |t| {
            t.hung_since.get_or_insert_with(std::time::Instant::now);
        });
        let others = sharing_renderer(tab).len();
        show(tab, PageProblem::unresponsive_sharing(&url, others));
    }
}

/// The other tabs whose page runs in `tab`'s renderer process, with their
/// browser and address. Ending the process ends them too. Only with
/// `TANDEM_SHARE_RENDERERS` can there be any.
fn sharing_renderer(tab: TabId) -> Vec<(TabId, String)> {
    let Some(ids) = with_tab(tab, |t| {
        t.browser.as_ref().map(LiveBrowser::sharing_renderer)
    })
    .flatten()
    .filter(|ids| !ids.is_empty()) else {
        return Vec::new();
    };
    TABS.with(|tabs| {
        tabs.borrow()
            .iter()
            .filter(|(id, t)| {
                **id != tab && t.browser.as_ref().is_some_and(|b| ids.contains(&b.id()))
            })
            .map(|(id, t)| (*id, t.url.clone()))
            .collect()
    })
}

/// Records how a hang ended and how long it lasted, if the tab was hung.
/// `ended` is one of `tandem_telemetry::HANG_ENDS`.
fn hang_ended(tab: TabId, ended: &'static str) {
    let Some(since) = with_tab(tab, |t| t.hung_since.take()).flatten() else {
        return;
    };
    tandem_telemetry::record(tandem_telemetry::Event::PageUnresponsive {
        ended,
        wait_ms: u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX),
    });
}

/// The tab's hung page answers again. Uncovers it if it still shows the hang.
pub(crate) fn responsive(tab: TabId) {
    let cleared = with_tab(tab, |t| {
        let hung = t
            .problem
            .as_ref()
            .is_some_and(|(p, _)| p.kind == ProblemKind::Unresponsive);
        if hung { t.problem.take() } else { None }
    })
    .flatten();
    hang_ended(tab, "recovered");
    if cleared.is_some() {
        tracing::info!(%tab, "hung page answers again");
    }
    drop(cleared);
}

fn show(tab: TabId, problem: PageProblem) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    tracing::info!(%tab, title = %problem.title, "tab shows a problem");
    // Replace any problem already shown. Build outside the borrow: showing touches
    // AppKit, which may call back into us.
    let Some(view) = with_tab(tab, |t| {
        drop(t.problem.take());
        t.view.clone()
    }) else {
        return;
    };
    let page = ProblemPage::show(
        mtm,
        &view,
        &problem,
        Box::new(move |action| act(tab, action)),
    );
    with_tab(tab, |t| t.problem = Some((problem, page)));
}

/// Runs the button the human picked.
fn act(tab: TabId, action: ProblemAction) {
    let Some((browser, url)) = with_tab(tab, |t| {
        let url = t
            .problem
            .as_ref()
            .map(|(p, _)| p.url.clone())
            .unwrap_or_default();
        (t.browser.clone(), url)
    }) else {
        return;
    };
    tracing::info!(%tab, ?action, "problem action");
    if webkit_tabs::holds(tab) {
        webkit_tabs::act(tab, action, &url);
        return;
    }
    let Some(browser) = browser else {
        return;
    };
    match action {
        ProblemAction::TryAgain if url.is_empty() => browser.reload(),
        ProblemAction::TryAgain => browser.load(&url),
        ProblemAction::GoBack => browser.back(),
        ProblemAction::VisitAnyway => browser.trust_certificate_and_load(&url),
        ProblemAction::Reload => {
            hang_ended(tab, "reloaded");
            reload_hung(tab, &browser, url);
        }
        ProblemAction::Wait => {
            hang_ended(tab, "waited");
            browser.wait_unresponsive();
            let dismissed = with_tab(tab, |t| t.problem.take()).flatten();
            drop(dismissed);
        }
    }
}

/// Ends a hung page and loads it again. Chromium can end the stuck renderer, which
/// keeps the tab's history, once its own monitor has called the page hung. Before
/// that, the tab starts over with a new browser.
fn reload_hung(tab: TabId, browser: &LiveBrowser, url: String) {
    let others = sharing_renderer(tab);
    if browser.end_unresponsive() {
        with_tab(tab, |t| t.ending_hung = Some(url));
        // The tabs that shared its process end with it, and load again too, as
        // the sheet said, rather than tell of a crash.
        for (other, url) in others {
            with_tab(other, |t| t.ending_hung = Some(url));
        }
        return;
    }
    let Some(restart) = with_tab(tab, |t| Rc::clone(&t.restart)) else {
        return;
    };
    tracing::info!(%tab, "starting a hung tab over with a new browser");
    let dismissed = with_tab(tab, |t| t.problem.take()).flatten();
    drop(dismissed);
    restart(&url);
}
