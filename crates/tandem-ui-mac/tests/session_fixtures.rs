//! Every past session file version loads, migrates and restores without losing a tab.
//!
//! The files in `fixtures/session/` were rebuilt from the shape `SavedSession` had
//! at each version in the history of `model/saved.rs`, and are never edited. A
//! version bump adds a new fixture here, and [`every_version_has_a_fixture`] fails
//! until it does.

#![allow(clippy::expect_used)] // Helpers below are test-only but not `#[test]` fns.

use std::fs;
use std::path::PathBuf;

use serde_json::Value;
use tandem_ui_mac::model::saved::{OLDEST_VERSION, VERSION};
use tandem_ui_mac::model::{Browser, ClosedBy, SavedSession, Section};
use tandem_ui_mac::store;

fn fixture_path(version: u32) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/session")
        .join(format!("v{version}.json"))
}

/// One saved tab as the raw file has it: URL, title and pinned page.
type RawTab = (String, String, Option<String>);

/// The tabs a raw file holds, read with `serde_json::Value` so the reading does
/// not depend on today's `SavedSession`: per space its name, pinned and tabs,
/// then the Essentials, Default's first, then each profile's.
/// One saved space as the raw file has it: name, pinned tabs and tabs.
type RawSpace = (String, Vec<RawTab>, Vec<RawTab>);

fn raw_tabs(json: &Value) -> (Vec<RawSpace>, Vec<RawTab>) {
    let tabs = |v: &Value| -> Vec<RawTab> {
        v.as_array()
            .map(|list| {
                list.iter()
                    .map(|t| {
                        let s = |k: &str| t.get(k).and_then(Value::as_str).map(str::to_owned);
                        (
                            s("url").unwrap_or_default(),
                            s("title").unwrap_or_default(),
                            s("pinned_url"),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let spaces = json["spaces"]
        .as_array()
        .map(|spaces| {
            spaces
                .iter()
                .map(|s| {
                    let name = s["name"].as_str().unwrap_or_default().to_owned();
                    (name, tabs(&s["pinned"]), tabs(&s["tabs"]))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut essentials = tabs(&json["essentials"]);
    for profile in json["profiles"].as_array().into_iter().flatten() {
        essentials.extend(tabs(&profile["essentials"]));
    }
    (spaces, essentials)
}

fn restored_tabs(b: &Browser, ids: &[tandem_core::TabId]) -> Vec<RawTab> {
    ids.iter()
        .map(|id| {
            let t = b.tab(*id).expect("restored tab");
            (t.url.clone(), t.title.clone(), t.pinned_url.clone())
        })
        .collect()
}

/// Loads a fixture through the store, as a launch does, and restores it.
fn load_fixture(version: u32) -> (Value, SavedSession, Browser) {
    let bytes = fs::read(fixture_path(version)).expect("fixture exists");
    let raw: Value = serde_json::from_slice(&bytes).expect("fixture is JSON");
    assert_eq!(
        raw["version"], version,
        "fixture v{version} says its version"
    );

    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join(store::FILE_NAME), &bytes).expect("copy fixture");
    let saved = store::read(dir.path())
        .value
        .unwrap_or_else(|| panic!("v{version} loads"));
    assert_eq!(saved.version, VERSION);
    let (browser, _) = saved.restore();
    (raw, saved, browser)
}

#[test]
fn every_version_has_a_fixture() {
    for version in OLDEST_VERSION..=VERSION {
        assert!(
            fixture_path(version).exists(),
            "add tests/fixtures/session/v{version}.json for session version {version}"
        );
    }
}

#[test]
fn every_fixture_restores_every_tab() {
    for version in OLDEST_VERSION..=VERSION {
        let (raw, saved, b) = load_fixture(version);
        let (spaces, essentials) = raw_tabs(&raw);
        let count = essentials.len()
            + spaces
                .iter()
                .map(|(_, p, t)| p.len() + t.len())
                .sum::<usize>();
        let other_windows: usize = raw["windows"].as_array().map_or(0, |w| {
            w.iter()
                .map(|w| {
                    let (spaces, essentials) = raw_tabs(w);
                    essentials.len()
                        + spaces
                            .iter()
                            .map(|(_, p, t)| p.len() + t.len())
                            .sum::<usize>()
                })
                .sum()
        });
        assert_eq!(
            saved.tab_count(),
            count + other_windows,
            "v{version} kept every saved tab"
        );
        let all: usize = saved
            .restore_windows()
            .iter()
            .map(|(b, _)| b.tabs().count())
            .sum();
        assert_eq!(
            all,
            count + other_windows,
            "v{version} restored every window's tabs"
        );
        assert_eq!(
            b.tabs().count(),
            count,
            "v{version} restored every saved tab"
        );

        assert_eq!(b.spaces().len(), spaces.len(), "v{version} spaces");
        for (space, (name, pinned, tabs)) in b.spaces().iter().zip(&spaces) {
            assert_eq!(space.name(), name, "v{version} space name");
            let got_pinned = restored_tabs(&b, space.pinned());
            for (got, want) in got_pinned.iter().zip(pinned) {
                assert_eq!(
                    (&got.0, &got.1),
                    (&want.0, &want.1),
                    "v{version} pinned tab"
                );
                // Before version 2 a pinned tab's page is the one it was saved on.
                let page = want.2.clone().unwrap_or_else(|| want.0.clone());
                assert_eq!(
                    got.2.as_deref(),
                    Some(page.as_str()),
                    "v{version} pinned page"
                );
            }
            assert_eq!(got_pinned.len(), pinned.len(), "v{version} pinned count");
            let got_tabs = restored_tabs(&b, space.tabs());
            let want_tabs: Vec<RawTab> = tabs
                .iter()
                .map(|(u, t, _)| (u.clone(), t.clone(), None))
                .collect();
            assert_eq!(got_tabs, want_tabs, "v{version} tabs in {name}");
        }
        assert_eq!(
            restored_tabs(&b, &b.all_essentials().collect::<Vec<_>>()),
            essentials,
            "v{version} Essentials"
        );
        assert!(
            b.tabs().all(|t| t.agent.is_none()),
            "v{version} has no agent tabs"
        );
    }
}

#[test]
fn fixtures_keep_what_each_version_added() {
    let (_, _, v1) = load_fixture(1);
    assert_eq!(v1.active_space().name(), "Work");
    let home = &v1.spaces()[0];
    let active = home
        .active()
        .and_then(|id| v1.tab(id))
        .map(|t| t.url.as_str());
    assert_eq!(active, Some("https://docs.test/a?b=c#d"));
    assert!(home.is_collapsed(Section::Pinned));
    assert_eq!(v1.typed_urls(), ["https://new.test/", "https://old.test/"]);

    let (_, _, v2) = load_fixture(2);
    let thread = v2.tab(v2.spaces()[0].pinned()[0]).expect("pinned tab");
    assert!(
        thread.left_pinned_page(),
        "v2 keeps a pinned tab's own page"
    );

    let (_, _, v3) = load_fixture(3);
    let home = &v3.spaces()[0];
    let folders: Vec<_> = home
        .folders()
        .iter()
        .map(|f| {
            (
                f.name(),
                f.is_collapsed(),
                restored_tabs(&v3, f.tabs()).len(),
            )
        })
        .collect();
    assert_eq!(folders, [("Trip", true, 2), ("Reading", false, 1)]);
    let work = &v3.spaces()[1];
    assert_eq!(
        work.active(),
        Some(v3.essentials()[1]),
        "v3 space shows an Essential"
    );

    let (_, saved, v4) = load_fixture(4);
    let names: Vec<_> = v4
        .profiles()
        .list()
        .iter()
        .map(|p| p.name().to_owned())
        .collect();
    assert_eq!(names, ["Work", "Side project"]);
    assert_eq!(v4.spaces()[1].profile(), Some(saved.profiles[0].session));
    assert_eq!(v4.spaces()[2].profile(), Some(saved.profiles[1].session));
    assert_eq!(v4.active_space().name(), "Side project");

    let (_, _, v5) = load_fixture(5);
    let home = &v5.spaces()[0];
    let folders: Vec<_> = home
        .folders()
        .iter()
        .map(|f| (f.name(), f.section(), f.is_collapsed(), f.tabs().len()))
        .collect();
    assert_eq!(
        folders,
        [
            ("Trip", Section::Pinned, false, 1),
            ("Shopping", Section::Tabs, true, 2),
        ]
    );
    let active = home
        .active()
        .and_then(|id| v5.tab(id))
        .map(|t| t.title.as_str());
    assert_eq!(active, Some("Chair"), "v5 shows a tab in a folded folder");
    assert!(v5.closed_entries().is_empty(), "v5 has no closed tabs");

    let (_, _, mut v6) = load_fixture(6);
    let closed: Vec<_> = v6
        .closed_entries()
        .iter()
        .map(|e| (e.title.clone(), e.by.clone()))
        .collect();
    assert_eq!(
        closed,
        [
            ("Old".to_owned(), ClosedBy::Archive),
            ("Agent page".to_owned(), ClosedBy::Agent("claude".into())),
            ("Rug".to_owned(), ClosedBy::You),
            ("Lamp".to_owned(), ClosedBy::You),
        ]
    );
    assert_eq!(v6.closed_count(), 3, "v6 keeps a bulk close as one");
    let shopping = v6.spaces()[0].folders()[1].id();
    v6.reopen_closed();
    v6.reopen_closed();
    let lamp = v6.reopen_closed().expect("the bulk close comes back");
    assert_eq!(v6.spaces()[0].folder_of(lamp), Some(shopping));

    let (_, v7, _) = load_fixture(7);
    let windows = v7.restore_windows();
    assert_eq!(windows.len(), 2, "v7 keeps the second window");
    let (second, sidebar) = &windows[1];
    assert!(sidebar.is_compact());
    assert_eq!(second.active_space().name(), "Errands");
    assert_eq!(second.essentials().len(), 1);
    let reading = &second.spaces()[0];
    assert_eq!(reading.folders().len(), 2);
    assert_eq!(reading.folders()[1].name(), "Later");
    assert!(reading.folders()[1].is_collapsed());
    let pinned = reading.pinned()[0];
    assert_eq!(reading.folder_of(pinned), Some(reading.folders()[0].id()));
    assert_eq!(
        second.tab(pinned).and_then(|t| t.pinned_url.as_deref()),
        Some("https://docs.example/")
    );
    let (_, v6, _) = load_fixture(6);
    assert!(v6.windows.is_empty(), "v6 reads as one window");

    let (_, _, mut v8) = load_fixture(8);
    let work = v8.spaces()[1].profile();
    assert!(work.is_some(), "v8 Work space keeps its profile");
    assert_eq!(v8.essentials_of(None).len(), 1, "v8 Default grid");
    let grid = v8.essentials_of(work).to_vec();
    assert_eq!(grid.len(), 2, "v8 Work grid");
    v8.switch_space(1);
    assert_eq!(v8.essentials(), grid, "v8 Work space shows Work's grid");
    assert_eq!(v8.active_space().active(), Some(grid[1]));
    assert_eq!(v8.profile_of(grid[0]), work);
}

#[test]
fn restoring_a_fixture_then_saving_it_again_is_stable() {
    for version in OLDEST_VERSION..=VERSION {
        let (_, saved, b) = load_fixture(version);
        let saved = SavedSession {
            windows: Vec::new(),
            ..saved
        };
        let (_, sidebar) = saved.restore();
        let again = SavedSession::capture(&b, &sidebar);
        assert_eq!(again.tab_count(), saved.tab_count(), "v{version}");
        let (b2, _) = again.restore();
        assert_eq!(
            SavedSession::capture(&b2, &sidebar),
            again,
            "v{version} is a fixed point"
        );
    }
}
