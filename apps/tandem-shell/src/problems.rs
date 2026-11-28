//! Failed loads, broken certificates and crashed pages in the visible tabs.
//!
//! Each tab registers its view here when it is made. When its page reports a
//! failure, a [`ProblemPage`] covers the view. The next page to commit clears it. Everything
//! runs on the main thread.

use std::{cell::RefCell, collections::HashMap};

use objc2::{MainThreadMarker, Message as _, rc::Retained};
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_engine_cef::embed::LiveBrowser;
use tandem_ui_mac::mac::ProblemPage;
use tandem_ui_mac::model::problem::{PageProblem, ProblemAction};

struct TabState {
    view: Retained<NSView>,
    /// None until the tab's browser arrives.
    browser: Option<LiveBrowser>,
    /// The page's last address, to reload after a crash.
    url: String,
    can_go_back: bool,
    /// What the tab shows now, if anything.
    problem: Option<(PageProblem, ProblemPage)>,
}

thread_local! {
    static TABS: RefCell<HashMap<TabId, TabState>> = RefCell::new(HashMap::new());
}

fn with_tab<R>(tab: TabId, f: impl FnOnce(&mut TabState) -> R) -> Option<R> {
    TABS.with(|t| t.borrow_mut().get_mut(&tab).map(f))
}

/// Registers a tab's view, the one its browser fills.
pub(crate) fn attach(tab: TabId, view: &NSView) {
    TABS.with(|t| {
        t.borrow_mut().insert(
            tab,
            TabState {
                view: view.retain(),
                browser: None,
                url: String::new(),
                can_go_back: false,
                problem: None,
            },
        );
    });
}

/// The tab's browser arrived.
pub(crate) fn set_browser(tab: TabId, browser: LiveBrowser) {
    with_tab(tab, |t| t.browser = Some(browser));
}

/// Forgets a closed or unloaded tab, and removes its problem view.
pub(crate) fn detach(tab: TabId) {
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
/// Loading state is not enough: Chromium loads its own error page after a failure,
/// which would clear the problem the moment it appeared.
pub(crate) fn load_started(tab: TabId) {
    let cleared = with_tab(tab, |t| t.problem.take()).flatten();
    drop(cleared);
}

/// The main frame failed to load `url` with a Chromium net error.
pub(crate) fn load_failed(tab: TabId, url: &str, code: i32) {
    let can_go_back = with_tab(tab, |t| t.can_go_back).unwrap_or(false);
    if let Some(problem) = PageProblem::load_failed(url, code, can_go_back) {
        // Only failures the human sees. Cancelled loads are not problems.
        tandem_telemetry::record(tandem_telemetry::Event::PageLoadFailed { code });
        show(tab, problem);
    }
}

/// The tab's page process crashed.
pub(crate) fn crashed(tab: TabId) {
    tandem_telemetry::record(tandem_telemetry::Event::PageCrashed);
    let Some(url) = with_tab(tab, |t| t.url.clone()) else {
        return;
    };
    show(tab, PageProblem::crashed(&url));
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
        t.browser.clone().map(|b| (b, url))
    })
    .flatten() else {
        return;
    };
    tracing::info!(%tab, ?action, "problem action");
    match action {
        ProblemAction::TryAgain if url.is_empty() => browser.reload(),
        ProblemAction::TryAgain => browser.load(&url),
        ProblemAction::GoBack => browser.back(),
        ProblemAction::VisitAnyway => browser.trust_certificate_and_load(&url),
    }
}
