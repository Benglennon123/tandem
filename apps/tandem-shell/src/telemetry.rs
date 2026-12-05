//! Starts telemetry from the human's settings and keeps it in step with them.
//!
//! What is sent, and how to turn it off, is in `docs/telemetry.md`. The two
//! switches live in Settings, Privacy. A change applies at once.

use std::cell::RefCell;
use std::time::Duration;

use objc2_foundation::{NSBundle, NSString};
use tandem_settings::{ImportSettings, Settings, SettingsStore, TelemetrySettings};
use tandem_telemetry::{Consent, Event};

/// How long quitting waits for the last events to go out.
const QUIT_WAIT: Duration = Duration::from_secs(2);

thread_local! {
    /// The settings as last seen, to tell which section a change touched.
    static LAST: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

fn consent(t: TelemetrySettings) -> Consent {
    Consent {
        usage: t.usage,
        crash_reports: t.crash_reports,
    }
}

/// Starts telemetry with the saved settings. Call once, early, on the main thread.
pub(crate) fn start() {
    let profile = tandem_core::paths::default_profile_dir();
    let store = SettingsStore::open(&profile);
    let outcome = store.outcome();
    let settings = store.get().clone();
    let options = tandem_telemetry::Options {
        profile,
        version: version(),
        consent: consent(settings.telemetry),
        first_run: !settings.welcome.shown,
    };
    if let Err(error) = tandem_telemetry::start(options) {
        tracing::warn!(%error, "telemetry did not start");
    }
    // The first open of the settings is the one that finds damage.
    crate::reliability::report("settings", outcome);
    LAST.with(|l| *l.borrow_mut() = Some(settings));
}

/// tandem's version as the bundle states it, which `scripts/release/bundle-shell-macos.sh`
/// stamps from `TANDEM_VERSION`. Cargo's own version, which stays `0.0.0`, is
/// only the fallback for a run from outside a bundle.
fn version() -> String {
    pick_version(bundle_version(), env!("CARGO_PKG_VERSION"))
}

/// `CFBundleShortVersionString` from the main bundle's Info.plist, if it has one.
fn bundle_version() -> Option<String> {
    let key = NSString::from_str("CFBundleShortVersionString");
    let value = NSBundle::mainBundle().objectForInfoDictionaryKey(&key)?;
    Some(value.downcast::<NSString>().ok()?.to_string())
}

/// The bundle's version when it gives one, or `fallback`.
fn pick_version(bundle: Option<String>, fallback: &str) -> String {
    bundle
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

/// Applies a settings change: the switches first, then which sections changed.
pub(crate) fn settings_changed(now: &Settings) {
    tandem_telemetry::set_consent(consent(now.telemetry));
    let before = LAST.with(|l| l.borrow_mut().replace(now.clone()));
    let Some(before) = before else {
        return;
    };
    for section in changed_sections(&before, now) {
        tandem_telemetry::record(Event::SettingChanged { section });
    }
    for browser in finished_imports(&before.import, &now.import) {
        tandem_telemetry::record(Event::ImportFinished { browser });
    }
}

/// The settings as last seen, for the daily usage summary. Main thread only.
pub(crate) fn last_settings() -> Option<Settings> {
    LAST.with(|l| l.borrow().clone())
}

/// Sends what waits. Call once the browser has closed.
pub(crate) fn shutdown() {
    tandem_telemetry::shutdown(QUIT_WAIT);
}

/// The sections the human changed. The welcome's own flag and import records
/// are not settings the human picks, so they are left out.
fn changed_sections(a: &Settings, b: &Settings) -> Vec<&'static str> {
    let mut out = Vec::new();
    if a.search != b.search {
        out.push("search");
    }
    if a.tabs != b.tabs {
        out.push("tabs");
    }
    if a.appearance != b.appearance {
        out.push("appearance");
    }
    if a.import.add_to_sidebar != b.import.add_to_sidebar {
        out.push("import");
    }
    if a.telemetry != b.telemetry {
        out.push("telemetry");
    }
    if a.links != b.links {
        out.push("links");
    }
    if a.shortcuts != b.shortcuts {
        out.push("shortcuts");
    }
    if a.agents != b.agents {
        out.push("agents");
    }
    if a.blocking != b.blocking {
        out.push("blocking");
    }
    out
}

/// Browsers whose import finished between `a` and `b`.
fn finished_imports(a: &ImportSettings, b: &ImportSettings) -> Vec<&'static str> {
    [
        ("safari", a.safari, b.safari),
        ("chrome", a.chrome, b.chrome),
        ("arc", a.arc, b.arc),
        ("brave", a.brave, b.brave),
        ("zen", a.zen, b.zen),
        ("firefox", a.firefox, b.firefox),
    ]
    .into_iter()
    .filter(|(_, was, now)| was != now && now.is_some())
    .map(|(name, _, _)| name)
    .collect()
}

#[cfg(test)]
mod tests {
    use tandem_settings::ImportRecord;

    use super::*;

    #[test]
    fn the_bundle_version_wins_over_cargos() {
        assert_eq!(pick_version(Some("0.1.0".into()), "0.0.0"), "0.1.0");
        assert_eq!(pick_version(Some(" 1.2.3\n".into()), "0.0.0"), "1.2.3");
        assert_eq!(pick_version(Some(String::new()), "0.0.0"), "0.0.0");
        assert_eq!(pick_version(None, "0.0.0"), "0.0.0");
    }

    #[test]
    fn only_touched_sections_are_named() {
        let a = Settings::default();
        let mut b = a.clone();
        b.tabs.unload_idle = false;
        b.welcome.shown = true;
        assert_eq!(changed_sections(&a, &b), ["tabs"]);
        assert!(changed_sections(&a, &a).is_empty());
    }

    #[test]
    fn a_new_import_record_is_a_finished_import() {
        let a = ImportSettings::default();
        let mut b = a.clone();
        b.arc = Some(ImportRecord::default());
        assert_eq!(finished_imports(&a, &b), ["arc"]);
        assert!(finished_imports(&b, &b).is_empty());
    }
}
