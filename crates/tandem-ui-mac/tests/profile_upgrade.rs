//! An update never loses or resets the human's stuff.
//!
//! Each folder in `fixtures/profiles/` is a whole profile as one tandem build left
//! it: the session, settings, site permissions, tailors, site rules and history,
//! with made-up data only. Its `formats.json` names the format of each file. The
//! test copies every profile, opens it with this build, checks that everything is
//! there, saves once with this build, and checks again.
//!
//! [`the_newest_profile_has_todays_formats`] fails as soon as any format changes,
//! until a new profile is added from the build before the change. Old profiles
//! stay, so every past format keeps a migration test. To add one, run the build
//! before the change with
//! `TANDEM_WRITE_PROFILE=<dir> cargo test -p tandem-ui-mac --test profile_upgrade -- --ignored`
//! and copy `<dir>` into `fixtures/profiles/<number>-<date>-<what>/`, numbered so
//! the folders sort oldest first.

#![allow(clippy::expect_used)] // Helpers below are test-only but not `#[test]` fns.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tandem_core::site_rule::RuleAuthor;
use tandem_core::{Decision, SitePermission};
use tandem_history::{HistoryStore, Visitor};
use tandem_session::SitePermissions;
use tandem_settings::{SearchEngine, SettingsStore};
use tandem_site_rules::{SitePattern as RulePattern, SiteRuleStore};
use tandem_tailors::{Body, MadeBy, RunAt, SitePattern, TailorStore};
use tandem_ui_mac::store;

fn profiles_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/profiles")
}

/// Every fixture profile, oldest first. Folder names start with a number.
fn profiles() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(profiles_dir())
        .expect("fixture profiles")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.is_dir())
        .collect();
    all.sort();
    all
}

/// The formats this build writes, as `formats.json` names them.
fn todays_formats() -> Value {
    json!({
        "session": tandem_ui_mac::model::saved::VERSION,
        "settings": tandem_settings::VERSION,
        "permissions": tandem_session::permissions::FORMAT_VERSION,
        "tailors": tandem_tailors::VERSION,
        "history": tandem_history::SCHEMA_VERSION,
        "site_rules": tandem_site_rules::SCHEMA_VERSION,
    })
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("dir");
    for entry in fs::read_dir(from).expect("read fixture") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy");
        }
    }
}

const MAIL: &str = "https://mail.example/";
const MEET: &str = "https://meet.example";
const NEWS: &str = "https://news.example/today";

/// Checks that the profile in `dir` holds everything [`write_profile`] put there.
fn check_profile(dir: &Path, ctx: &str) {
    let read = store::read(dir);
    assert_eq!(
        read.outcome(),
        tandem_durable::Outcome::Clean,
        "{ctx}: session read cleanly"
    );
    let session = read.value.expect("session");
    let raw: Value = serde_json::from_slice(&fs::read(dir.join(store::FILE_NAME)).expect("file"))
        .expect("session JSON");
    assert_eq!(session.tab_count(), raw_tab_count(&raw), "{ctx}: every tab");
    let windows = session.restore_windows();
    assert_eq!(
        windows.len(),
        1 + raw["windows"].as_array().map_or(0, Vec::len),
        "{ctx}: every window"
    );
    let restored: usize = windows.iter().map(|(b, _)| b.tabs().count()).sum();
    assert_eq!(restored, session.tab_count(), "{ctx}: every tab restored");
    let raws = std::iter::once(&raw).chain(raw["windows"].as_array().into_iter().flatten());
    for (i, ((browser, _), raw)) in windows.iter().zip(raws).enumerate() {
        let list = |v: &Value| v.as_array().map_or(0, Vec::len);
        let spaces = raw["spaces"].as_array().expect("spaces");
        let ctx = format!("{ctx} window {i}");
        assert_eq!(browser.spaces().len(), spaces.len(), "{ctx}: spaces");
        assert_eq!(
            browser.essentials_of(None).len(),
            list(&raw["essentials"]),
            "{ctx}: Essentials"
        );
        for saved in raw["profiles"].as_array().into_iter().flatten() {
            let session = serde_json::from_value(saved["session"].clone()).expect("session id");
            assert_eq!(
                browser.essentials_of(Some(session)).len(),
                list(&saved["essentials"]),
                "{ctx}: a profile's Essentials"
            );
        }
        for (space, saved) in browser.spaces().iter().zip(spaces) {
            assert_eq!(
                space.name(),
                saved["name"].as_str().unwrap_or_default(),
                "{ctx}"
            );
            assert_eq!(
                space.pinned().len(),
                list(&saved["pinned"]),
                "{ctx}: pinned"
            );
            assert_eq!(
                space.folders().len(),
                list(&saved["folders"]),
                "{ctx}: folders"
            );
        }
        assert_eq!(
            browser.closed_count(),
            list(&raw["closed"]),
            "{ctx}: closed tabs"
        );
    }

    let settings = SettingsStore::open(dir);
    assert_eq!(settings.outcome(), tandem_durable::Outcome::Clean, "{ctx}");
    assert_eq!(
        settings.get().search.engine,
        SearchEngine::Kagi,
        "{ctx}: search engine"
    );
    assert!(!settings.get().search.suggestions, "{ctx}: suggestions off");
    assert_eq!(
        settings.get().tabs.unload_after_minutes,
        25,
        "{ctx}: unload time"
    );

    let permissions = SitePermissions::open(dir).expect("permissions open");
    assert_eq!(
        permissions.get(MEET, SitePermission::Camera),
        Some(Decision::Allow),
        "{ctx}: camera allowed"
    );
    assert_eq!(
        permissions.get(MEET, SitePermission::Location),
        Some(Decision::Deny),
        "{ctx}: location denied"
    );

    let tailors = TailorStore::open(dir);
    let list = tailors.list().expect("tailors");
    assert_eq!(list.len(), 2, "{ctx}: tailors");
    assert_eq!(
        tailors.active_set().tailors.len(),
        1,
        "{ctx}: one approved and on"
    );
    assert_eq!(
        tailors.sites_off().expect("off").len(),
        1,
        "{ctx}: a site off"
    );

    let rules = SiteRuleStore::open(dir)
        .expect("site rules")
        .list()
        .expect("list");
    assert_eq!(rules.len(), 2, "{ctx}: site rules");
    assert!(
        rules.iter().any(|r| r.text == "Never pay without asking"),
        "{ctx}"
    );

    let history = HistoryStore::open(dir).expect("history");
    let mail = history.get(MAIL).expect("get").expect("mail visited");
    assert_eq!(mail.human_visits, 3, "{ctx}: visit counts");
    assert!(
        history.get(NEWS).expect("get").is_some(),
        "{ctx}: agent visit"
    );
}

/// The tabs a raw session file holds, read without today's `SavedSession`.
fn raw_tab_count(raw: &Value) -> usize {
    let list = |v: &Value| v.as_array().map_or(0, Vec::len);
    let grids: usize = raw["profiles"]
        .as_array()
        .map_or(0, |p| p.iter().map(|p| list(&p["essentials"])).sum());
    let own = list(&raw["essentials"])
        + grids
        + raw["spaces"].as_array().map_or(0, |spaces| {
            spaces
                .iter()
                .map(|s| list(&s["pinned"]) + list(&s["tabs"]))
                .sum()
        });
    own + raw["windows"]
        .as_array()
        .map_or(0, |w| w.iter().map(raw_tab_count).sum())
}

/// Saves every store once with this build, as the first minutes after an update do.
fn save_with_this_build(dir: &Path) {
    let session = store::read(dir).value.expect("session");
    store::write(&dir.join(store::FILE_NAME), &session).expect("session write");
    let mut settings = SettingsStore::open(dir);
    settings.update(|_| {}).expect("settings write");
    SitePermissions::open(dir)
        .expect("permissions")
        .set(
            "https://later.example",
            [(SitePermission::Camera, Decision::Deny)],
        )
        .expect("permissions write");
    let tailors = TailorStore::open(dir);
    let first = tailors.list().expect("tailors")[0].id.clone();
    let on = tailors.get(&first).expect("tailor").on;
    tailors.set_on(&first, on).expect("tailor write");
    HistoryStore::open(dir)
        .expect("history")
        .record_visit(
            "https://later.example/",
            "Later",
            &Visitor::Human,
            SystemTime::now(),
        )
        .expect("history write");
}

#[test]
fn every_past_profile_opens_with_nothing_lost() {
    let all = profiles();
    assert!(!all.is_empty(), "at least one fixture profile");
    for profile in all {
        let ctx = profile
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let dir = tempfile::tempdir().expect("temp dir");
        copy_dir(&profile, dir.path());
        check_profile(dir.path(), &ctx);
        save_with_this_build(dir.path());
        check_profile(dir.path(), &format!("{ctx} after a save"));
    }
}

#[test]
fn the_newest_profile_has_todays_formats() {
    let newest = profiles().pop().expect("a fixture profile");
    let formats: Value =
        serde_json::from_slice(&fs::read(newest.join("formats.json")).expect("formats.json"))
            .expect("formats JSON");
    assert_eq!(
        formats,
        todays_formats(),
        "a file format changed. Keep {} and add a fixture profile written by the build \
         before the change, so the migration has a test. See this file's docs.",
        newest.display()
    );
}

/// Writes a fixture profile with this build's formats. Run by hand, see the docs.
#[test]
#[ignore = "writes a fixture profile, run by hand"]
fn write_profile() {
    let Some(dir) = std::env::var_os("TANDEM_WRITE_PROFILE").map(PathBuf::from) else {
        return;
    };
    fs::create_dir_all(&dir).expect("dir");
    // The richest session fixture: spaces, pinned, Essentials, folders, closed tabs.
    let version = tandem_ui_mac::model::saved::VERSION;
    let session = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/fixtures/session/v{version}.json"));
    fs::copy(session, dir.join(store::FILE_NAME)).expect("session");

    let mut settings = SettingsStore::open(&dir);
    settings
        .update(|s| {
            s.search.engine = SearchEngine::Kagi;
            s.search.suggestions = false;
            s.tabs.unload_after_minutes = 25;
        })
        .expect("settings");

    let permissions = SitePermissions::open(&dir).expect("permissions");
    permissions
        .set(
            MEET,
            [
                (SitePermission::Camera, Decision::Allow),
                (SitePermission::Location, Decision::Deny),
            ],
        )
        .expect("permissions");

    let tailors = TailorStore::open(&dir);
    let body = |name: &str, site: &str| Body {
        name: name.to_owned(),
        sites: vec![SitePattern::parse(site).expect("site")],
        css: "aside { display: none }".to_owned(),
        js: None,
        run_at: RunAt::Ready,
    };
    let live = tailors
        .propose(None, body("Quiet news", "news.example"), MadeBy::You, 1)
        .expect("tailor");
    tailors.approve(&live.id).expect("approve");
    tailors
        .propose(
            None,
            body("Waiting", "shop.example"),
            MadeBy::Agent {
                name: "claude".to_owned(),
            },
            2,
        )
        .expect("tailor");
    tailors
        .set_site_off(&SitePattern::parse("old.example").expect("site"), true)
        .expect("off");

    let rules = SiteRuleStore::open(&dir).expect("site rules");
    let bank = RulePattern::parse("bank.example").expect("site");
    rules
        .add(&bank, "Never pay without asking", RuleAuthor::Human)
        .expect("rule");
    rules
        .add(
            &bank,
            "Statements are under Documents",
            RuleAuthor::Agent("claude".to_owned()),
        )
        .expect("rule");
    drop(rules);

    let history = HistoryStore::open(&dir).expect("history");
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000);
    for _ in 0..3 {
        history
            .record_visit(MAIL, "Inbox", &Visitor::Human, at)
            .expect("visit");
    }
    history
        .record_visit(NEWS, "Today", &Visitor::Agent("claude".to_owned()), at)
        .expect("visit");
    drop(history);

    // Backups are this build's own, not part of the format.
    for entry in walk(&dir) {
        let name = entry.to_string_lossy();
        if name.ends_with(".bak") || name.ends_with("-wal") || name.ends_with("-shm") {
            fs::remove_file(&entry).expect("remove");
        }
    }
    let formats = serde_json::to_vec_pretty(&todays_formats()).expect("formats");
    fs::write(dir.join("formats.json"), formats).expect("formats");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).expect("read").flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}
