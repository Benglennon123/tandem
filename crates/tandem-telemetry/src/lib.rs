//! Anonymous usage, error and crash reports, sent only while the human allows it.
//!
//! This crate owns what tandem tells us about how it is used and how it fails. It
//! is built to be read by anyone who wonders what leaves their Mac:
//!
//! - [`Event`] is the closed list of everything that can be recorded. No event
//!   holds a URL, a title, a search, typed text or a path.
//! - [`Consent`] is the two switches in Settings. Each applies at once. The
//!   environment can force both off with `DO_NOT_TRACK=1`.
//! - Only a release build made with `TANDEM_TELEMETRY_KEY` sends anything. See
//!   [`build_sends`].
//! - Every recorded event is also written to `<profile>/telemetry/sent.jsonl`.
//!
//! - [`feedback`] is separate: a message the human writes and sends on purpose.
//!
//! Call [`start`] once when the app launches, then [`record`] from anywhere.
//! Before [`start`], and while the matching switch is off, [`record`] does
//! nothing. Call [`shutdown`] on quit. `docs/telemetry.md` has the full picture.

mod consent;
mod crash;
mod errors;
mod event;
mod exit;
pub mod feedback;
mod install_kind;
mod perf;
mod scrub;
mod sender;
mod store;
mod usage;
mod wire;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

pub use consent::{Consent, Endpoint, build_sends, channel};
pub use crash::install_panic_hook;
pub use errors::ErrorLayer;
pub use event::{
    Actor, CLIENTS, Event, Feature, HANG_ENDS, Missing, NAMES, NET_KINDS, SETUP_OUTCOMES, Via,
    WAIT_BUCKETS, WELCOME_ENDS, WELCOME_STEPS, client_kind, net_kind, wait_bucket,
};
pub use exit::PreviousExit;
pub use perf::{
    HANG_PLACES, LOAD_PHASES, LastTool, Launch, LoadPhases, LoadSummary, LoadTimes, MemoryMb,
    PagesServed, Reloads, Resources, Responsiveness, SERVED_SOURCES, SampleReason,
};
pub use usage::{BROWSERS, Daily, Disk, SCRIPT_ERRORS, Script, script_error};
pub use wire::Record;

use sender::Msg;

static USAGE: AtomicBool = AtomicBool::new(false);
static CRASHES: AtomicBool = AtomicBool::new(false);
static RUNNING: OnceLock<Running> = OnceLock::new();

struct Running {
    tx: Mutex<Sender<Msg>>,
    started: Instant,
    folder: store::Folder,
}

/// What [`start`] needs.
#[derive(Debug, Clone)]
pub struct Options {
    /// tandem's profile folder. Telemetry keeps its files in `telemetry/` there.
    pub profile: PathBuf,
    /// tandem's version.
    pub version: String,
    /// What the human allows, from their settings.
    pub consent: Consent,
    /// True on the first launch of this profile.
    pub first_run: bool,
}

/// The local log of every recorded event, for a profile.
#[must_use]
pub fn log_path(profile: &Path) -> PathBuf {
    store::Folder::new(profile).log()
}

/// True while usage events may be recorded.
#[must_use]
pub fn usage_allowed() -> bool {
    USAGE.load(Ordering::Relaxed)
}

/// True while crash reports and error places may be recorded.
#[must_use]
pub fn crash_reports_allowed() -> bool {
    CRASHES.load(Ordering::Relaxed)
}

/// Starts telemetry: installs the panic hook, starts the sending thread, and
/// records `app_started`. Crash reports from the last launch are read on that
/// thread, so this returns at once. Calling it again does nothing.
pub fn start(options: Options) -> Result<(), TelemetryError> {
    if RUNNING.get().is_some() {
        return Ok(());
    }
    let folder = store::Folder::new(&options.profile);
    let previous_exit = exit::begin(&folder);
    install_panic_hook(folder.crashes(), options.version.clone());
    let (tx, rx) = mpsc::channel();
    let setup = sender::Setup {
        folder,
        endpoint: Endpoint::built_in(),
        version: options.version,
        session: uuid::Uuid::new_v4().to_string(),
        reports: std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library/Logs/DiagnosticReports")),
    };
    // Set before the thread starts: it reads the switches on startup.
    set_switches(options.consent.with_env());
    std::thread::Builder::new()
        .name("tandem-telemetry".to_owned())
        .spawn(move || sender::run(setup, rx))
        .map_err(TelemetryError::Thread)?;
    let running = Running {
        tx: Mutex::new(tx),
        started: Instant::now(),
        folder: store::Folder::new(&options.profile),
    };
    if RUNNING.set(running).is_err() {
        return Ok(());
    }
    if !options.consent.with_env().any() {
        send(Msg::Forget);
    }
    tracing::info!(
        usage = usage_allowed(),
        crash_reports = crash_reports_allowed(),
        sends = build_sends(),
        "telemetry"
    );
    record(Event::AppStarted {
        first_run: options.first_run,
        previous_exit: previous_exit.name(),
    });
    Ok(())
}

fn set_switches(consent: Consent) {
    USAGE.store(consent.usage, Ordering::Relaxed);
    CRASHES.store(consent.crash_reports, Ordering::Relaxed);
}

fn send(msg: Msg) {
    if let Some(running) = RUNNING.get() {
        let _ = running
            .tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(msg);
    }
}

/// Records one event, if its switch is on. Never blocks.
pub fn record(event: Event) {
    let allowed = if event.is_diagnostic() {
        crash_reports_allowed()
    } else {
        usage_allowed()
    };
    if allowed {
        send(Msg::Event {
            name: event.name(),
            properties: event.properties(),
        });
    }
}

/// A fresh random ID, for something telemetry needs to tell apart, such as one
/// agent connection. Never derived from anything about the human or their Mac.
#[must_use]
pub fn random_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// True the first time it is asked on each UTC day while usage is on, so a
/// daily summary goes out once a day however often tandem launches.
#[must_use]
pub fn daily_due() -> bool {
    let Some(running) = RUNNING.get() else {
        return false;
    };
    if !usage_allowed() {
        return false;
    }
    let today = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    running.folder.take_daily(today)
}

/// Applies a change to the switches at once. Turning both off drops what waits
/// to be sent and forgets the install ID.
pub fn set_consent(consent: Consent) {
    let consent = consent.with_env();
    set_switches(consent);
    if !consent.any() {
        send(Msg::Forget);
    }
}

/// Records `app_quit`, sends what waits for up to `timeout`, and saves the rest
/// for the next launch.
pub fn shutdown(timeout: Duration) {
    let Some(running) = RUNNING.get() else {
        return;
    };
    record(Event::AppQuit {
        minutes: running.started.elapsed().as_secs() / 60,
    });
    exit::end(&running.folder);
    let (done, wait) = mpsc::channel();
    send(Msg::Shutdown(done));
    let _ = wait.recv_timeout(timeout);
}

/// Everything that can go wrong in `tandem-telemetry`.
#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    /// Reading or writing a telemetry file failed.
    #[error("telemetry file {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: std::io::Error,
    },
    /// An event could not be encoded.
    #[error("encoding telemetry: {0}")]
    Encode(#[from] serde_json::Error),
    /// The sending thread did not start.
    #[error("starting the telemetry thread: {0}")]
    Thread(std::io::Error),
    /// Feedback did not reach PostHog.
    #[error("sending feedback: {0}")]
    Send(reqwest::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_recorded_before_start() {
        assert!(!usage_allowed());
        record(Event::PageUnresponsive {
            ended: "recovered",
            wait_ms: 1,
        });
        shutdown(Duration::from_millis(1));
    }
}
