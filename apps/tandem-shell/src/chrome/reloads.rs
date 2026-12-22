//! What memory savings cost the human: tabs that load again when they come back,
//! and back or forward steps the back/forward cache missed.
//!
//! The content source tells this module as tabs hide, unload, show, commit and
//! finish loading, and the engine reports each back or forward step.
//! `tandem_memory::feel::Returns` classifies them. Each return and step logs at
//! debug under `tandem::perf`, goes to the memory history as a note, and counts
//! toward the `tab_reloads` telemetry event. Private windows are left out. See
//! docs/performance.md.

use std::cell::RefCell;
use std::time::Instant;

use tandem_core::TabId;
use tandem_engine_cef::history_step::HistoryStep;
use tandem_memory::feel::{self, Note, Reason, Returns, whole_ms};
use tandem_telemetry::{Event, Reloads};
use tandem_ui_mac::model::UnloadReason;

thread_local! {
    /// Every normal window's tabs. Main thread only.
    static RETURNS: RefCell<Returns<TabId>> = RefCell::new(Returns::default());
}

fn with<R>(f: impl FnOnce(&mut Returns<TabId>) -> R) -> R {
    RETURNS.with(|r| f(&mut r.borrow_mut()))
}

fn pid() -> i32 {
    i32::try_from(std::process::id()).unwrap_or(0)
}

/// The tab left the screen.
pub(super) fn hidden(tab: TabId) {
    with(|r| r.hidden(tab, Instant::now()));
}

/// The tab gave its page back. Unloads for a new profile are not savings.
pub(super) fn unloaded(tab: TabId, reason: UnloadReason) {
    let reason = match reason {
        UnloadReason::Idle => Reason::Idle,
        UnloadReason::Pressure => Reason::Pressure,
        UnloadReason::Away => Reason::Away,
        UnloadReason::Profile => return,
    };
    with(|r| r.unloaded(tab, reason, Instant::now()));
}

/// The tab came on screen.
pub(super) fn shown(tab: TabId) {
    let shown = with(|r| r.shown(tab, Instant::now()));
    if shown.switch {
        tandem_memory::note_switch();
        feel::switched();
    }
    if shown.returning {
        tracing::debug!(target: "tandem::perf", what = "tab return", %tab, "unloaded tab loads again");
    }
}

/// The tab's main frame committed a document.
pub(super) fn committed(tab: TabId) {
    with(|r| r.committed(tab, Instant::now()));
}

/// The tab stopped loading.
pub(super) fn loaded(tab: TabId) {
    let Some(back) = with(|r| r.loaded(tab, Instant::now())) else {
        return;
    };
    tracing::debug!(
        target: "tandem::perf",
        what = "tab return",
        %tab,
        reason = back.reason.label(),
        away_s = back.away.as_secs(),
        unloaded_s = back.unloaded.as_secs(),
        commit_ms = back.commit.map(whole_ms),
        done_ms = whole_ms(back.done),
        "came back to an unloaded tab"
    );
    feel::note(Note::of_return(&back, tandem_memory::history::now(), pid()));
}

/// The tab's page failed to load.
pub(super) fn failed(tab: TabId) {
    with(|r| r.failed(tab));
}

/// The tab closed.
pub(super) fn closed(tab: TabId) {
    with(|r| r.closed(tab));
}

/// A back or forward step finished. The engine logged it.
pub(super) fn step(step: HistoryStep) {
    feel::note(Note::Step {
        at: tandem_memory::history::now(),
        pid: pid(),
        cached: step.cached,
        commit_ms: whole_ms(step.commit),
        done_ms: whole_ms(step.done),
    });
}

/// The `tab_reloads` event for everything since the last one. None when nothing
/// happened.
pub(super) fn event() -> Option<Event> {
    let t = feel::take_totals();
    if t.is_empty() {
        return None;
    }
    let (return_p50_ms, return_p90_ms) = Reloads::percentiles(t.return_ms);
    let (step_miss_p50_ms, _) = Reloads::percentiles(t.step_miss_ms);
    // Unloading while the human is away is a kind of idle unloading.
    let [idle, unloads_pressure, away] = t.unloads;
    let unloads_idle = idle + away;
    let [idle, freed_mb_pressure, away] = t.freed_mb;
    let freed_mb_idle = idle + away;
    let [idle, returns_pressure, away] = t.returns;
    let returns_idle = idle + away;
    Some(Event::TabReloads(Reloads {
        unloads_idle,
        unloads_pressure,
        freed_mb_idle,
        freed_mb_pressure,
        returns_idle,
        returns_pressure,
        return_p50_ms,
        return_p90_ms,
        switches: t.switches,
        steps: t.steps,
        step_misses: t.step_misses,
        step_miss_p50_ms,
        warn_minutes: t.warn_minutes,
        critical_minutes: t.critical_minutes,
        swapped_out_mb: t.swapped_out_mb,
    }))
}
