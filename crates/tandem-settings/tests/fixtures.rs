//! Settings files written by past builds still load with every choice kept.
//!
//! The file has been version 1 since it landed, and sections were added to it
//! over time. Each fixture in `fixtures/` has the shape one past build wrote,
//! rebuilt from the history of this crate, and is never edited:
//!
//! - `01`: search and import, the first settings file.
//! - `02`: adds the tabs section, search suggestions and the welcome.
//! - `03`: adds appearance, with the old `paper` and `ink` theme names, and
//!   auto-archive.
//! - `04`: imports from every browser and `add_to_sidebar`.
//! - `05`: adds telemetry, with usage turned off.
//! - `06`: links from other apps as tabs, before link rules.
//!
//! A new section or version adds a fixture here.

#![allow(clippy::expect_used)] // Helpers below are test-only but not `#[test]` fns.

use std::fs;
use std::path::{Path, PathBuf};

use tandem_settings::{
    AgentAccent, AgentActivity, AutoArchive, Density, FILE_NAME, OtherAppLinks, SearchEngine,
    Settings, SettingsStore, SidebarSide, TelemetrySettings, Theme, VERSION,
};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Opens a fixture as the profile's settings file, the way a launch does.
fn open(name: &str) -> (tempfile::TempDir, SettingsStore) {
    let bytes = fs::read(fixtures().join(name)).expect("fixture exists");
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join(FILE_NAME), bytes).expect("copy fixture");
    let store = SettingsStore::open(dir.path());
    assert!(
        !dir.path().join("settings.json.bad").exists(),
        "{name} was not set aside"
    );
    assert_eq!(store.get().version, VERSION, "{name}");
    (dir, store)
}

/// Saves the settings and opens them again, as the next launch does.
fn resave(dir: &Path, store: &mut SettingsStore) -> Settings {
    store.update(|_| {}).expect("save");
    SettingsStore::open(dir).get().clone()
}

#[test]
fn every_fixture_is_tested() {
    let mut names: Vec<_> = fs::read_dir(fixtures())
        .expect("fixtures dir")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "01-search-and-import.json",
            "02-tabs-suggestions-welcome.json",
            "03-appearance-paper-and-ink.json",
            "04-all-browsers-imported.json",
            "05-telemetry-usage-off.json",
            "06-links-as-tabs.json",
        ]
    );
}

#[test]
fn first_file_keeps_search_and_import() {
    let (dir, mut store) = open("01-search-and-import.json");
    let s = store.get().clone();
    assert_eq!(
        s.search.engine,
        SearchEngine::Custom {
            template: "https://search.test/?q=%s".into()
        }
    );
    let safari = s.import.safari.expect("safari import kept");
    assert_eq!(
        (safari.at_unix, safari.bookmarks, safari.history),
        (1_795_564_800, 12, 340)
    );
    assert_eq!(s.import.chrome, None);
    // Sections the file predates read as their defaults.
    let fresh = Settings::default();
    assert_eq!(s.tabs, fresh.tabs);
    assert_eq!(s.appearance, fresh.appearance);
    assert!(s.search.suggestions, "suggestions default to on");
    assert_eq!(resave(dir.path(), &mut store), s);
}

#[test]
fn tabs_and_welcome_file_keeps_its_choices() {
    let (dir, mut store) = open("02-tabs-suggestions-welcome.json");
    let s = store.get().clone();
    assert_eq!(s.search.engine, SearchEngine::Kagi);
    assert!(!s.search.suggestions);
    assert!(!s.tabs.unload_idle);
    assert_eq!(s.tabs.unload_after_minutes, 10);
    assert_eq!(s.tabs.auto_archive, AutoArchive::Off);
    assert!(s.welcome.shown, "the welcome does not show again");
    assert_eq!(s.import.chrome.map(|r| r.bookmarks), Some(3));
    assert_eq!(resave(dir.path(), &mut store), s);
}

#[test]
fn paper_and_ink_themes_read_as_light_and_dark() {
    let (dir, mut store) = open("03-appearance-paper-and-ink.json");
    let s = store.get().clone();
    assert_eq!(s.search.engine, SearchEngine::DuckDuckGo);
    assert_eq!(s.tabs.unload_after_minutes, 45);
    assert_eq!(s.tabs.auto_archive, AutoArchive::Days7);
    let a = &s.appearance;
    assert_eq!(a.theme, Theme::Dark);
    assert_eq!(a.accent, AgentAccent::Moss);
    assert_eq!(a.density, Density::Compact);
    assert_eq!(a.sidebar_side, SidebarSide::Right);
    assert!(!a.paper_grain);
    assert_eq!(a.agent_activity, AgentActivity::NeedsMeOnly);
    let again = resave(dir.path(), &mut store);
    assert_eq!(again, s);
    let written = fs::read_to_string(dir.path().join(FILE_NAME)).expect("saved");
    assert!(
        written.contains(r#""theme": "dark""#),
        "the new name is written"
    );
}

#[test]
fn every_browser_import_is_kept() {
    let (dir, mut store) = open("04-all-browsers-imported.json");
    let s = store.get().clone();
    assert_eq!(s.search.engine, SearchEngine::Bing);
    assert!(!s.import.add_to_sidebar);
    assert_eq!(s.import.arc.map(|r| r.history), Some(1200));
    assert_eq!(s.import.zen.map(|r| r.bookmarks), Some(7));
    assert_eq!(s.import.brave, None);
    assert_eq!(s.tabs.auto_archive, AutoArchive::Hours12);
    assert_eq!(s.appearance.theme, Theme::Light);
    assert_eq!(s.appearance.accent, AgentAccent::Plum);
    assert!(s.appearance.paper_grain);
    assert!(!s.welcome.shown);
    // Files from before telemetry get its defaults: both switches on.
    assert_eq!(s.telemetry, TelemetrySettings::default());
    assert_eq!(resave(dir.path(), &mut store), s);
}

#[test]
fn telemetry_switches_are_kept() {
    let (dir, mut store) = open("05-telemetry-usage-off.json");
    let s = store.get().clone();
    assert!(!s.telemetry.usage);
    assert!(s.telemetry.crash_reports);
    assert!(s.welcome.shown);
    assert_eq!(resave(dir.path(), &mut store), s);
}

#[test]
fn links_from_before_rules_keep_their_choice() {
    let (dir, mut store) = open("06-links-as-tabs.json");
    let s = store.get().clone();
    assert_eq!(s.links.from_other_apps, OtherAppLinks::Tab);
    assert!(s.links.rules.list().is_empty());
    assert!(!s.blocking.ads_and_trackers);
    assert_eq!(resave(dir.path(), &mut store), s);
}
