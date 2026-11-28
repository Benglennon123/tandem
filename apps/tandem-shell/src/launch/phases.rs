//! Launch bookkeeping as plain data: which phases have happened, when, and
//! whether the launch is done and within budget. No clock and no logging, so it
//! tests without CEF.

use std::time::Duration;

/// The longest a launch may take to put the first window on screen before it
/// logs as slow.
pub(crate) const WINDOW_BUDGET: Duration = Duration::from_secs(1);

/// A point in the launch, each measured from process start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Chromium's browser context is ready and pages can open.
    CefReady,
    /// The first window is at least partly on screen.
    Window,
    /// The active tab's first page committed.
    FirstCommit,
    /// The active tab's first load failed, and Chromium showed its error page
    /// instead. It ends the wait for a page just as a commit does.
    FirstFailure,
    /// The MCP socket is bound and agents can connect.
    McpReady,
}

impl Phase {
    /// The `what` value the phase logs under.
    pub(crate) fn what(self) -> &'static str {
        match self {
            Self::CefReady => "launch cef",
            Self::Window => "launch window",
            Self::FirstCommit => "launch first commit",
            Self::FirstFailure => "launch first failure",
            Self::McpReady => "launch mcp",
        }
    }
}

/// Rebuilding the saved session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Restore {
    /// How long the rebuild took, not counting time before it began.
    pub(crate) took: Duration,
    /// Tabs restored, Essentials and pinned tabs included.
    pub(crate) tabs: usize,
    /// Spaces restored.
    pub(crate) spaces: usize,
}

/// What the MCP server did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mcp {
    #[default]
    Pending,
    Ready(Duration),
    Failed,
}

/// Whether the launch waits for a first page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    /// Not known yet: the window has not been built.
    #[default]
    Unknown,
    /// An active tab exists and its page will commit.
    Expected,
    /// No tab is open, as on a fresh profile.
    None,
}

/// Every phase seen so far.
#[derive(Debug, Default)]
pub(crate) struct Launch {
    cef: Option<Duration>,
    window: Option<Duration>,
    commit: Option<Duration>,
    page_failed: bool,
    mcp: Mcp,
    page: Page,
    restore: Option<Restore>,
    summarized: bool,
}

/// The one line logged when the launch is done. Times are from process start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Summary {
    /// To CEF ready.
    pub(crate) cef: Duration,
    /// To the first window on screen.
    pub(crate) window: Duration,
    /// To the active tab's first commit. None when no tab was open.
    pub(crate) first_commit: Option<Duration>,
    /// Whether that first page was Chromium's error page, after a failed load.
    pub(crate) first_page_failed: bool,
    /// To the MCP server listening. None when it failed to start.
    pub(crate) mcp: Option<Duration>,
    /// The session rebuild, when a session was restored.
    pub(crate) restore: Option<Restore>,
}

impl Summary {
    /// Whether the first window took longer than [`WINDOW_BUDGET`].
    pub(crate) fn slow(&self) -> bool {
        over_budget(self.window)
    }

    /// The latest phase: when the launch counts as done.
    pub(crate) fn total(&self) -> Duration {
        [
            Some(self.cef),
            Some(self.window),
            self.first_commit,
            self.mcp,
        ]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or_default()
    }
}

/// Whether `window`, the time to the first window, is over budget.
pub(crate) fn over_budget(window: Duration) -> bool {
    window > WINDOW_BUDGET
}

impl Launch {
    /// Records `phase` at `at`. Returns false if it was already recorded, so each
    /// phase logs once.
    pub(crate) fn mark(&mut self, phase: Phase, at: Duration) -> bool {
        let slot = match phase {
            Phase::CefReady => &mut self.cef,
            Phase::Window => &mut self.window,
            Phase::FirstCommit => &mut self.commit,
            Phase::FirstFailure => {
                if self.commit.is_some() {
                    return false;
                }
                self.commit = Some(at);
                self.page_failed = true;
                return true;
            }
            Phase::McpReady => {
                if self.mcp != Mcp::Pending {
                    return false;
                }
                self.mcp = Mcp::Ready(at);
                return true;
            }
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(at);
        true
    }

    /// The MCP server could not start. The launch stops waiting for it.
    pub(crate) fn mcp_failed(&mut self) {
        if self.mcp == Mcp::Pending {
            self.mcp = Mcp::Failed;
        }
    }

    /// Says whether the first window has a tab whose page the launch waits for.
    pub(crate) fn expect_page(&mut self, expected: bool) {
        self.page = if expected { Page::Expected } else { Page::None };
    }

    /// Records the session rebuild.
    pub(crate) fn restored(&mut self, restore: Restore) {
        self.restore = Some(restore);
    }

    /// The summary, once every phase the launch waits for is in. Returns it only
    /// the first time, so the summary logs once.
    pub(crate) fn take_summary(&mut self) -> Option<Summary> {
        if self.summarized {
            return None;
        }
        let first_commit = match self.page {
            Page::Unknown => return None,
            Page::Expected => Some(self.commit?),
            Page::None => None,
        };
        let mcp = match self.mcp {
            Mcp::Pending => return None,
            Mcp::Ready(at) => Some(at),
            Mcp::Failed => None,
        };
        let summary = Summary {
            cef: self.cef?,
            window: self.window?,
            first_commit,
            first_page_failed: self.page_failed,
            mcp,
            restore: self.restore,
        };
        self.summarized = true;
        Some(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn ready(launch: &mut Launch) {
        launch.mark(Phase::CefReady, ms(200));
        launch.mark(Phase::McpReady, ms(210));
        launch.mark(Phase::Window, ms(400));
    }

    #[test]
    fn each_phase_records_once() {
        let mut launch = Launch::default();
        assert!(launch.mark(Phase::Window, ms(400)));
        assert!(!launch.mark(Phase::Window, ms(900)));
        assert!(launch.mark(Phase::McpReady, ms(10)));
        assert!(!launch.mark(Phase::McpReady, ms(20)));
    }

    #[test]
    fn waits_for_the_first_commit_when_a_tab_is_open() {
        let mut launch = Launch::default();
        launch.expect_page(true);
        ready(&mut launch);
        assert_eq!(launch.take_summary(), None);
        launch.mark(Phase::FirstCommit, ms(650));
        let summary = launch.take_summary();
        assert_eq!(summary.map(|s| s.first_commit), Some(Some(ms(650))));
        assert_eq!(summary.map(|s| s.total()), Some(ms(650)));
    }

    #[test]
    fn a_failed_first_load_ends_the_wait_for_a_page() {
        let mut launch = Launch::default();
        launch.expect_page(true);
        ready(&mut launch);
        assert!(launch.mark(Phase::FirstFailure, ms(500)));
        assert!(!launch.mark(Phase::FirstCommit, ms(700)));
        let summary = launch.take_summary();
        assert_eq!(summary.map(|s| s.first_commit), Some(Some(ms(500))));
        assert_eq!(summary.map(|s| s.first_page_failed), Some(true));
    }

    #[test]
    fn a_fresh_profile_finishes_at_the_window() {
        let mut launch = Launch::default();
        launch.expect_page(false);
        ready(&mut launch);
        let summary = launch.take_summary();
        assert_eq!(summary.map(|s| s.first_commit), Some(None));
        assert_eq!(summary.map(|s| s.total()), Some(ms(400)));
    }

    #[test]
    fn waits_until_the_window_is_built() {
        let mut launch = Launch::default();
        ready(&mut launch);
        assert_eq!(launch.take_summary(), None);
        launch.expect_page(false);
        assert!(launch.take_summary().is_some());
    }

    #[test]
    fn waits_for_mcp_unless_it_failed() {
        let mut launch = Launch::default();
        launch.expect_page(false);
        launch.mark(Phase::CefReady, ms(200));
        launch.mark(Phase::Window, ms(400));
        assert_eq!(launch.take_summary(), None);
        launch.mcp_failed();
        assert_eq!(launch.take_summary().map(|s| s.mcp), Some(None));
    }

    #[test]
    fn summarizes_once() {
        let mut launch = Launch::default();
        launch.expect_page(false);
        ready(&mut launch);
        assert!(launch.take_summary().is_some());
        assert_eq!(launch.take_summary(), None);
    }

    #[test]
    fn carries_the_restore() {
        let restore = Restore {
            took: ms(35),
            tabs: 30,
            spaces: 3,
        };
        let mut launch = Launch::default();
        launch.restored(restore);
        launch.expect_page(false);
        ready(&mut launch);
        assert_eq!(launch.take_summary().and_then(|s| s.restore), Some(restore));
    }

    #[test]
    fn the_budget_is_one_second_to_the_window() {
        assert!(!over_budget(ms(1000)));
        assert!(over_budget(ms(1001)));
        let mut launch = Launch::default();
        launch.expect_page(false);
        launch.mark(Phase::CefReady, ms(900));
        launch.mcp_failed();
        launch.mark(Phase::Window, ms(1400));
        assert_eq!(launch.take_summary().map(|s| s.slow()), Some(true));
    }

    #[test]
    fn phases_log_under_launch_whats() {
        assert_eq!(Phase::Window.what(), "launch window");
        assert_eq!(Phase::FirstCommit.what(), "launch first commit");
    }
}
