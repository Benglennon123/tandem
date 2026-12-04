//! The responsiveness benchmark's scripted session, run inside the app.
//!
//! With `TANDEM_RESPONSIVENESS_SESSION=<rounds>`, a thread waits, then runs the
//! steps of `model::scripted_session` on the main thread one by one. Each step is
//! stamped with the time it was sent, as macOS stamps a key press, and runs inside
//! that stamp, so it is timed to its frame exactly as the human's shortcut is. No
//! event is simulated and nothing outside the app is touched.
//!
//! It starts when the file named by `TANDEM_RESPONSIVENESS_START` exists, so the
//! benchmark can finish with the pages first, or else after
//! `TANDEM_RESPONSIVENESS_DELAY_MS`, 3 seconds by default. New tabs open
//! `TANDEM_RESPONSIVENESS_URL`, `about:blank` by default. When it ends it flushes
//! what it measured to the profile and logs `responsiveness session done`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use objc2_foundation::NSProcessInfo;
use tandem_engine_cef::embed::post_to_ui;
use tandem_responsiveness::recorder;
use tandem_ui_mac::model::scripted_session::{STEP_GAP, ScriptedStep, plan, rounds_from};

/// How long the session waits for its start file before giving up.
const START_WAIT: Duration = Duration::from_secs(900);

/// Starts the session if the environment asks for one.
pub(crate) fn start_from_env() {
    let Some(rounds) = rounds_from(
        std::env::var("TANDEM_RESPONSIVENESS_SESSION")
            .ok()
            .as_deref(),
    ) else {
        return;
    };
    let start = std::env::var_os("TANDEM_RESPONSIVENESS_START").map(PathBuf::from);
    let delay = std::env::var("TANDEM_RESPONSIVENESS_DELAY_MS")
        .ok()
        .and_then(|ms| ms.trim().parse::<u64>().ok())
        .map_or(Duration::from_secs(3), Duration::from_millis);
    let url = std::env::var("TANDEM_RESPONSIVENESS_URL").unwrap_or_else(|_| "about:blank".into());
    let steps = plan(rounds, &url);
    let spawned = std::thread::Builder::new()
        .name("tandem-responsiveness-session".to_owned())
        .spawn(move || {
            if !wait_to_start(start, delay) {
                tracing::warn!("responsiveness session never started");
                return;
            }
            tracing::info!(
                rounds,
                steps = steps.len(),
                "responsiveness session started"
            );
            for step in steps {
                std::thread::sleep(STEP_GAP);
                if !post_to_ui(move || run(&step, uptime())) {
                    return;
                }
            }
            std::thread::sleep(STEP_GAP);
            let _ = post_to_ui(|| {
                super::flush();
                tracing::info!("responsiveness session done");
            });
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "responsiveness session will not run");
    }
}

/// Waits for the start file, or the delay when there is none. False if the file
/// never came.
fn wait_to_start(start: Option<PathBuf>, delay: Duration) -> bool {
    let Some(file) = start else {
        std::thread::sleep(delay);
        return true;
    };
    let deadline = Instant::now() + START_WAIT;
    while Instant::now() < deadline {
        if file.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Seconds since boot, as macOS stamps events.
fn uptime() -> f64 {
    NSProcessInfo::processInfo().systemUptime()
}

/// Runs `step` in the most recent normal window, as an input stamped `sent`.
fn run(step: &ScriptedStep, sent: f64) {
    let Some(chrome) = crate::chrome::windows().and_then(|w| w.most_recent_normal()) else {
        return;
    };
    recorder::with_input(sent, || chrome.run_scripted(step));
}
