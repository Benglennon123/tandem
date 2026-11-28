//! Launch timing, under the `tandem::perf` target.
//!
//! Every phase is measured from process start, as the kernel records it, so the
//! time before `main` and loading the Chromium framework count too. Each phase
//! logs at debug with `what` and `elapsed_us`. One summary line logs at info when
//! the launch is done, and goes out as the `app_launched` telemetry event. `slow
//! launch` logs at info when the first window takes longer than
//! [`phases::WINDOW_BUDGET`]. See docs/performance.md and docs/telemetry.md.
//!
//! The bookkeeping is plain data in [`phases`]. This file holds the clock, the
//! shared state and the log lines.

#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod phases;

#[cfg(feature = "cef")]
pub(crate) use glue::*;

#[cfg(feature = "cef")]
mod glue {
    use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
    use std::time::{Duration, Instant};

    use tandem_core::TabId;

    use super::phases::{Launch, Phase, Restore, Summary, WINDOW_BUDGET, over_budget};

    /// When the process started.
    static START: OnceLock<Instant> = OnceLock::new();
    /// Every phase seen so far. Phases arrive from the main and MCP threads.
    static LAUNCH: LazyLock<Mutex<Launch>> = LazyLock::new(Mutex::default);
    /// The tab whose first commit ends the launch. Set once, on the main thread.
    static FIRST_TAB: OnceLock<TabId> = OnceLock::new();

    /// Fixes the clock to process start. Call first thing in `main`. Later calls,
    /// and every other function here, reuse it.
    pub(crate) fn start() -> Instant {
        *START.get_or_init(|| {
            let now = Instant::now();
            tandem_memory::process_age()
                .and_then(|age| now.checked_sub(age))
                .unwrap_or(now)
        })
    }

    /// Logs how long the process ran before `main`: loading the executable and
    /// its libraries, and anything macOS checks first. Call once, right after
    /// [`start`].
    pub(crate) fn main_reached() {
        let elapsed_us = us(since_start());
        tracing::debug!(target: "tandem::perf", what = "launch main", elapsed_us, "timed");
    }

    /// Runs one step of the launch and logs its own length as `what`, with
    /// `at_us`, when it ended from process start. Only for one-off launch work.
    pub(crate) fn step<R>(what: &'static str, f: impl FnOnce() -> R) -> R {
        let began = Instant::now();
        let out = f();
        let elapsed_us = us(began.elapsed());
        let at_us = us(since_start());
        tracing::debug!(target: "tandem::perf", what, elapsed_us, at_us, "timed");
        out
    }

    fn since_start() -> Duration {
        start().elapsed()
    }

    fn launch() -> MutexGuard<'static, Launch> {
        LAUNCH.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn us(d: Duration) -> u64 {
        u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
    }

    /// Records a phase now, logs it, and logs the summary if the launch is done.
    pub(crate) fn mark(phase: Phase) {
        let at = since_start();
        let summary = {
            let mut launch = launch();
            if !launch.mark(phase, at) {
                return;
            }
            launch.take_summary()
        };
        let what = phase.what();
        let elapsed_us = us(at);
        tracing::debug!(target: "tandem::perf", what, elapsed_us, "timed");
        if phase == Phase::Window && over_budget(at) {
            let budget_us = us(WINDOW_BUDGET);
            tracing::info!(target: "tandem::perf", what, elapsed_us, budget_us, "slow launch");
        }
        if let Some(summary) = summary {
            log_summary(&summary);
        }
    }

    /// Chromium is ready. Call first thing in CEF's ready hook.
    pub(crate) fn cef_ready() {
        mark(Phase::CefReady);
    }

    /// The first window is on screen.
    pub(crate) fn window_on_screen() {
        mark(Phase::Window);
    }

    /// The MCP server is listening.
    pub(crate) fn mcp_ready() {
        mark(Phase::McpReady);
    }

    /// The MCP server did not start. The summary stops waiting for it.
    pub(crate) fn mcp_failed() {
        let summary = {
            let mut launch = launch();
            launch.mcp_failed();
            launch.take_summary()
        };
        if let Some(summary) = summary {
            log_summary(&summary);
        }
    }

    /// The first window is built. `tab` is its active tab, whose first commit
    /// ends the launch, or None when no tab is open.
    pub(crate) fn first_window(tab: Option<TabId>) {
        if let Some(tab) = tab {
            let _ = FIRST_TAB.set(tab);
        }
        let summary = {
            let mut launch = launch();
            launch.expect_page(tab.is_some());
            launch.take_summary()
        };
        if let Some(summary) = summary {
            log_summary(&summary);
        }
    }

    /// A page committed in `tab`. Counts only for the launch's first tab.
    pub(crate) fn page_committed(tab: TabId) {
        if FIRST_TAB.get() == Some(&tab) {
            mark(Phase::FirstCommit);
        }
    }

    /// A load failed in `tab`. Counts only for the launch's first tab, and only
    /// before it committed a page.
    pub(crate) fn page_failed(tab: TabId) {
        if FIRST_TAB.get() == Some(&tab) {
            mark(Phase::FirstFailure);
        }
    }

    /// The saved session was rebuilt in `took`, with `tabs` tabs in `spaces` spaces.
    pub(crate) fn restored(took: Duration, tabs: usize, spaces: usize) {
        launch().restored(Restore { took, tabs, spaces });
        let elapsed_us = us(took);
        tracing::debug!(
            target: "tandem::perf",
            what = "launch restore",
            elapsed_us,
            tabs,
            spaces,
            "timed"
        );
    }

    fn ms(d: Duration) -> u64 {
        u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
    }

    /// Logs the summary and sends it as `app_launched`.
    fn log_summary(summary: &Summary) {
        let restore = summary.restore;
        tandem_telemetry::record(tandem_telemetry::Event::AppLaunched(
            tandem_telemetry::Launch {
                launch_ms: ms(summary.total()),
                cef_ms: ms(summary.cef),
                window_ms: ms(summary.window),
                first_page_ms: summary.first_commit.map(ms),
                first_page_failed: summary.first_page_failed,
                mcp_ms: summary.mcp.map(ms),
                restore_ms: restore.map(|r| ms(r.took)),
                tabs: restore.map_or(0, |r| r.tabs),
                spaces: restore.map_or(0, |r| r.spaces),
                slow: summary.slow(),
            },
        ));
        tracing::info!(
            target: "tandem::perf",
            what = "launch",
            elapsed_us = us(summary.total()),
            cef_us = us(summary.cef),
            window_us = us(summary.window),
            first_commit_us = summary.first_commit.map(us),
            first_page_failed = summary.first_page_failed,
            mcp_us = summary.mcp.map(us),
            restore_us = restore.map(|r| us(r.took)),
            tabs = restore.map(|r| r.tabs),
            spaces = restore.map(|r| r.spaces),
            slow = summary.slow(),
            "launch done"
        );
    }
}
