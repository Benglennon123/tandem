//! Killing tandem while it saves 20,000 tabs never loses a tab.
//!
//! The saver is this test binary run again with [`CHILD`] set. It opens 20,000
//! tabs, then keeps opening one more and saving the session the way the app
//! does, through a [`store::SessionStore`] and its flush. After each save it
//! prints the tab count to stderr. The test kills it with `SIGKILL` at a random
//! moment, which nothing can catch, and loads the session as the next launch
//! would. Every tab of the last finished save must be there.

#![allow(clippy::expect_used, clippy::unwrap_used)] // Helpers below are test-only.

use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tandem_ui_mac::model::{Browser, SavedSession, Sidebar};
use tandem_ui_mac::store;

/// Set in the saver process to the profile folder it saves into.
const CHILD: &str = "SESSION_KILL_TEST_PROFILE";

/// Tabs the saver opens before its first save.
const TABS: usize = 20_000;

/// The saver. Does nothing unless the test below started it.
#[test]
#[ignore = "run only as the saver process"]
fn saver() {
    let Some(profile) = std::env::var_os(CHILD).map(PathBuf::from) else {
        return;
    };
    let mut browser = Browser::new("Personal");
    for n in 0..TABS {
        browser.open_tab(format!("https://site{n}.example/page"), format!("Page {n}"));
    }
    let sessions = store::SessionStore::start(&profile).unwrap();
    let mut window = sessions.window();
    for n in 0..=u64::MAX {
        browser.open_tab(format!("https://more{n}.example/"), "More");
        let session = SavedSession::capture(&browser, &Sidebar::default());
        let tabs = session.tab_count();
        window.update(session);
        sessions.flush();
        eprintln!("saved {tabs}");
    }
}

/// The next tab count the saver reports, or `None` once its stderr closes.
fn saved(lines: &mut impl Iterator<Item = std::io::Result<String>>) -> Option<usize> {
    lines.find_map(|line| line.ok()?.strip_prefix("saved ")?.parse().ok())
}

#[test]
fn a_kill_mid_save_keeps_every_tab_of_the_last_save() {
    for round in 0..6u64 {
        let profile = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["saver", "--exact", "--ignored", "--nocapture"])
            .env(CHILD, profile.path())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
        // Wait for a few saves, then kill at a moment that moves each round.
        let mut last = saved(&mut lines).expect("a first save");
        for _ in 0..1 + round % 3 {
            last = saved(&mut lines).expect("another save");
        }
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(round * 7 % 40));
        child.kill().unwrap();
        child.wait().unwrap();
        while let Some(n) = saved(&mut lines) {
            last = n;
        }

        let read = store::read(profile.path());
        let ctx = format!(
            "round {round}, killed {:?} after save of {last} tabs",
            start.elapsed()
        );
        assert!(
            read.set_aside.is_empty(),
            "{ctx}: set aside {:?}",
            read.set_aside
        );
        assert_eq!(read.outcome(), tandem_durable::Outcome::Clean, "{ctx}");
        let tabs = read
            .value
            .unwrap_or_else(|| panic!("{ctx}: session lost"))
            .tab_count();
        assert!(
            tabs == last || tabs == last + 1,
            "{ctx}: loaded {tabs} tabs"
        );
    }
}
