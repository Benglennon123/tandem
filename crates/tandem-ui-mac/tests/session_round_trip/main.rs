//! Session restore round trip over many generated browsers.
//!
//! Each seed builds a set of windows by applying random human and agent actions:
//! spaces, profiles, Essentials, pinned tabs and folders, split views, archived
//! tabs, agent tabs and take-overs, and private windows. Each window captures
//! only itself; the store puts every normal window in one file. The tests check
//! that capture, serialize, deserialize, migrate and restore give back the same
//! human state, window by window, and check the rules that make it differ on
//! purpose:
//!
//! - Agent tabs are not saved (ADR 0007). A space whose active tab was an agent
//!   tab comes back on its first tab.
//! - Private windows are never saved (ADR 0010).
//! - Splits are not saved, so split tabs come back as plain tabs.
//! - Closed tabs are saved, archived ones and agents' too, and come back on the
//!   closed list as yours.
//!
//! The generator is a small seeded PRNG rather than proptest, to keep the
//! dependency tree as it is. A failure prints its seed. Run one seed with
//! `TANDEM_SEED=<n> cargo test -p tandem-ui-mac --test session_round_trip`.

#![allow(clippy::expect_used)] // Helpers below are test-only but not `#[test]` fns.

mod generate;
mod view;

use generate::{Rng, Urls, act, other_windows};
use view::{expected, view};

use tandem_core::Control;
use tandem_ui_mac::model::saved::{VERSION, saves_window};
use tandem_ui_mac::model::{Browser, SavedSession, Section, Sidebar, WindowKind};
use tandem_ui_mac::store;

/// Seeds run by default. Each builds and checks one set of windows.
const SEEDS: u64 = 400;

/// Seeds that also go through the real file on disk, which syncs and is slower.
const DISK_SEEDS: u64 = 25;

/// The URLs a saved file must never hold.
fn forbidden_urls(main: &Browser, others: &[(WindowKind, Browser)]) -> Vec<String> {
    let agents = main
        .tabs()
        .filter(|t| t.agent.is_some())
        .map(|t| t.url.clone());
    let elsewhere = others
        .iter()
        .flat_map(|(_, b)| b.tabs().map(|t| t.url.clone()));
    agents.chain(elsewhere).collect()
}

fn check(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut urls = Urls { next: 0 };
    let mut main = Browser::new("Personal");
    let mut sidebar = Sidebar::default();
    for _ in 0..rng.below(60) {
        act(&mut main, &mut sidebar, &mut rng, &mut urls);
    }
    let others = other_windows(&mut rng, &mut urls);
    let ctx = format!("seed {seed}");

    // Private windows are never saved, whatever they hold.
    for (kind, b) in &others {
        assert_eq!(saves_window(*kind), !kind.is_private(), "{ctx}");
        if kind.is_private() {
            assert_eq!(
                SavedSession::capture_window(*kind, b, &Sidebar::default()),
                None,
                "{ctx}"
            );
        }
    }

    let saved = SavedSession::capture_window(WindowKind::Normal, &main, &sidebar)
        .expect("normal windows save");
    let bytes = serde_json::to_vec_pretty(&saved).expect("session encodes");
    let text = String::from_utf8(bytes.clone()).expect("JSON is UTF-8");
    let open = serde_json::to_string(&saved.clone().without_closed()).expect("session encodes");

    // Open agent tabs, other windows and private windows leave nothing in the
    // file. Closed tabs are kept, so only the open tabs are free of the rest.
    for url in forbidden_urls(&main, &others) {
        assert!(!text.contains(&url), "{ctx}: {url} must not be saved");
    }
    for host in ["private.test", "other-window.test"] {
        assert!(!text.contains(host), "{ctx}: no {host} tab is saved");
    }
    for host in [
        "agent.test",
        "private.test",
        "other-window.test",
        "archived.test",
    ] {
        assert!(!open.contains(host), "{ctx}: no open {host} tab is saved");
    }

    let loaded = if seed < DISK_SEEDS {
        let dir = tempfile::tempdir().expect("temp dir");
        store::write(&dir.path().join(store::FILE_NAME), &saved).expect("write");
        store::read(dir.path()).value.expect("load")
    } else {
        serde_json::from_slice::<SavedSession>(&bytes)
            .expect("decode")
            .migrate()
    };
    assert_eq!(loaded, saved, "{ctx}: the file reads back as written");
    assert_eq!(loaded.version, VERSION, "{ctx}");
    assert_eq!(
        loaded.clone().migrate(),
        loaded,
        "{ctx}: migrating the current version changes nothing"
    );

    let (after, after_sidebar) = loaded.restore();
    let want = expected(&main, &sidebar);
    let got = view(&after, &after_sidebar);
    assert_eq!(got, want, "{ctx}: restored state differs");

    // The rules the view does not show.
    assert!(
        after.tabs().all(|t| t.agent.is_none()),
        "{ctx}: agent tabs are dropped"
    );
    for space in after.spaces() {
        assert!(space.section(Section::Agents).is_empty(), "{ctx}");
    }
    assert_eq!(
        (after.closed_count(), after.closed_tab_count()),
        (main.closed_count(), main.closed_tab_count()),
        "{ctx}: the closed list comes back whole"
    );
    assert!(
        after.tabs().all(|t| after.split_of(t.id).is_none()),
        "{ctx}: splits are not saved"
    );
    let human = main.tabs().filter(|t| t.agent.is_none()).count();
    assert_eq!(
        after.tabs().count(),
        human,
        "{ctx}: every human tab comes back"
    );

    // Saving the restored browser gives the same file, except that a space that
    // showed nothing it could save now names its first tab. After that, restore
    // is a fixed point.
    let mut settled = saved.clone();
    for space in &mut settled.spaces {
        let has_own = !space.pinned.is_empty() || !space.tabs.is_empty();
        if space.active.is_none() && space.active_essential.is_none() && has_own {
            space.active = Some(0);
        }
    }
    let again = SavedSession::capture(&after, &after_sidebar);
    assert_eq!(again, settled, "{ctx}: second save differs");
    let (third, third_sidebar) = again.restore();
    assert_eq!(
        SavedSession::capture(&third, &third_sidebar),
        again,
        "{ctx}: third save differs"
    );
}

#[test]
fn capture_save_load_restore_round_trips() {
    if let Some(seed) = std::env::var("TANDEM_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        check(seed);
        return;
    }
    for seed in 0..SEEDS {
        check(seed);
    }
}

/// Every normal window goes through the shared store, in the order it opened,
/// and comes back as it was. Private windows never reach the file.
#[test]
fn every_normal_window_round_trips_through_the_store() {
    for seed in 0..DISK_SEEDS {
        let mut rng = Rng::new(seed);
        let mut urls = Urls { next: 0 };
        let mut main = Browser::new("Personal");
        let mut sidebar = Sidebar::default();
        for _ in 0..rng.below(60) {
            act(&mut main, &mut sidebar, &mut rng, &mut urls);
        }
        let others = other_windows(&mut rng, &mut urls);
        let ctx = format!("seed {seed}");

        let dir = tempfile::tempdir().expect("temp dir");
        let store = store::SessionStore::start(dir.path()).expect("store");
        let plain = Sidebar::default();
        let windows: Vec<(&Browser, &Sidebar)> = std::iter::once((&main, &sidebar))
            .chain(
                others
                    .iter()
                    .filter(|(k, _)| !k.is_private())
                    .map(|(_, b)| (b, &plain)),
            )
            .collect();
        let mut handles: Vec<_> = windows.iter().map(|_| store.window()).collect();
        // Windows save in any order; the file keeps the order they opened.
        for (i, handle) in handles.iter_mut().enumerate().rev() {
            let (b, sb) = windows[i];
            handle.update(SavedSession::capture(b, sb));
        }
        for (kind, b) in others.iter().filter(|(k, _)| k.is_private()) {
            assert_eq!(SavedSession::capture_window(*kind, b, &plain), None);
        }
        store.flush();

        let loaded = store::read(dir.path()).value.expect("load");
        let restored = loaded.restore_windows();
        assert_eq!(restored.len(), windows.len(), "{ctx}: every normal window");
        for (i, ((after, after_sidebar), (before, before_sidebar))) in
            restored.iter().zip(&windows).enumerate()
        {
            assert_eq!(
                view(after, after_sidebar),
                expected(before, before_sidebar),
                "{ctx}: window {i} differs"
            );
        }
        let text = std::fs::read_to_string(dir.path().join(store::FILE_NAME)).expect("file");
        assert!(
            !text.contains("private.test"),
            "{ctx}: no private tab is saved"
        );
    }
}

#[test]
fn the_generator_reaches_every_feature() {
    // Guards against a generator that quietly stops making the hard cases.
    let mut seen = [false; 8];
    for seed in 0..SEEDS {
        let mut rng = Rng::new(seed);
        let mut urls = Urls { next: 0 };
        let mut b = Browser::new("Personal");
        let mut sidebar = Sidebar::default();
        for _ in 0..rng.below(60) {
            act(&mut b, &mut sidebar, &mut rng, &mut urls);
        }
        let others = other_windows(&mut rng, &mut urls);
        let spaces = b.spaces();
        seen[0] |= spaces.len() > 1;
        seen[1] |= !b.essentials().is_empty();
        seen[2] |= spaces.iter().any(|s| !s.folders().is_empty());
        seen[3] |= b.tabs().any(|t| b.split_of(t.id).is_some());
        seen[4] |= b.closed_count() > 0;
        seen[5] |= b.tabs().any(|t| {
            t.agent
                .as_ref()
                .is_some_and(|a| a.control == Control::Human)
        });
        seen[6] |= spaces.iter().any(|s| s.profile().is_some());
        seen[7] |= others.iter().any(|(k, _)| k.is_private());
    }
    assert_eq!(
        seen, [true; 8],
        "spaces, Essentials, folders, splits, archive, take-over, profiles, private"
    );
}
