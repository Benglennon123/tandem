//! Responsiveness: starts the hang watcher, and now and then writes what
//! `tandem_responsiveness` measured to the profile and sends it as telemetry.
//!
//! The engine times input events, pages and their loads, and the chrome times its
//! actions. This module only moves their tallies: to `<profile>/responsiveness/`,
//! a file per day, and to one `responsiveness_sampled` event, a `load_phases`
//! event when anything loaded and a `pages_served` event when any page the human
//! waited on was served, while usage telemetry is on. It
//! flushes with each resource sample and on quit. `just responsiveness` reads the
//! files. See docs/performance.md, Responsiveness.

#[cfg(all(feature = "cef", target_os = "macos"))]
mod session;
mod telemetry;

#[cfg(all(feature = "cef", target_os = "macos"))]
use tandem_engine_cef::embed::post_to_ui;
#[cfg(all(feature = "cef", target_os = "macos"))]
use tandem_responsiveness::{daily, hang, recorder};

#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use session::start_from_env as start_session_from_env;

/// Starts the main thread hang watcher. Call once the main thread runs CEF.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn start_watcher() {
    if let Err(error) = hang::watch(post_to_ui) {
        tracing::warn!(%error, "main thread hangs will not be watched");
    }
}

/// Writes everything measured since the last flush to today's file, and sends its
/// totals while usage telemetry is on. Cheap: a lock and one appended line.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn flush() {
    let tally = recorder::take();
    if tally.is_empty() {
        return;
    }
    let dir = daily::dir_in(&tandem_core::paths::default_profile_dir());
    if let Err(error) = daily::append(&dir, &tally) {
        tracing::warn!(%error, "responsiveness not kept");
    }
    if tandem_telemetry::usage_allowed() {
        tandem_telemetry::record(tandem_telemetry::Event::ResponsivenessSampled(
            telemetry::totals(&tally),
        ));
        if let Some(phases) = telemetry::load_phases(&tally) {
            tandem_telemetry::record(tandem_telemetry::Event::LoadPhases(phases));
        }
        if let Some(served) = telemetry::pages_served(&tally) {
            tandem_telemetry::record(tandem_telemetry::Event::PagesServed(served));
        }
    }
}
