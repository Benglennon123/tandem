//! Seeded state the cases share: a large history and a full browser.
//!
//! Everything is made from the row number, so every run sees the same data.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use tandem_history::HistoryStore;
use tandem_history::fixtures::WORDS;
use tandem_ui_mac::model::{Browser, Section, Sidebar};

/// Pages in the seeded history.
pub(crate) const HISTORY_ROWS: usize = 100_000;

/// Imported bookmarks in the seeded history.
const BOOKMARKS: usize = 2_000;

/// Spaces in the seeded browser.
pub(crate) const SPACES: usize = 5;

/// Tabs in each space: pinned, then your tabs, then agent tabs.
const PINNED: usize = 8;
const WORKING: usize = 28;
pub(crate) const AGENT: usize = 4;

/// Tabs in the seeded browser, Essentials included.
pub(crate) const TABS: usize = SPACES * (PINNED + WORKING + AGENT);

fn word(n: usize) -> &'static str {
    WORDS[n % WORDS.len()]
}

/// A fixed "now", so frecency is the same on every run.
pub(crate) fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000)
}

/// A history store with [`HISTORY_ROWS`] pages and some bookmarks, in memory.
pub(crate) fn history() -> &'static Arc<HistoryStore> {
    static STORE: OnceLock<Arc<HistoryStore>> = OnceLock::new();
    STORE.get_or_init(|| {
        let _turn = crate::serial();
        let store = HistoryStore::in_memory().expect("in-memory history opens");
        store
            .seed_synthetic(HISTORY_ROWS, BOOKMARKS, now())
            .expect("seed history");
        Arc::new(store)
    })
}

/// A browser with [`SPACES`] spaces of pinned tabs, a folder, your tabs and
/// agent tabs, and a row of Essentials. [`TABS`] tabs in all.
pub(crate) fn browser() -> (Browser, Sidebar) {
    let mut b = Browser::new("Home");
    for s in 0..SPACES {
        if s > 0 {
            b.new_space(&format!("Space {s}"));
        }
        let mut pinned = Vec::new();
        for t in 0..PINNED + WORKING {
            let n = s * 100 + t;
            let id = b.open_tab(
                format!("https://{}{n}.example/{}", word(n), word(n / 3)),
                format!("{} {} {n}", word(n / 2), word(n / 5)),
            );
            if t < PINNED {
                pinned.push(id);
            }
        }
        for id in &pinned {
            b.set_pinned(*id, true).expect("tab pins");
        }
        b.new_folder(&pinned[2..5], Section::Pinned, Some("Work"))
            .expect("folder forms");
        for t in 0..AGENT {
            b.open_agent_tab(
                if t % 2 == 0 { "claude" } else { "codex" },
                format!("https://agent{s}{t}.example/"),
                "Agent page",
            );
        }
        if s == 0 {
            // Six Essentials, from the first space's tabs.
            let tabs: Vec<_> = b
                .active_space()
                .section(tandem_ui_mac::model::Section::Tabs)[..6]
                .to_vec();
            for (i, id) in tabs.into_iter().enumerate() {
                b.add_essential(id, i).expect("essential adds");
            }
        }
    }
    b.switch_space(0);
    (b, Sidebar::default())
}

#[test]
fn the_seeded_browser_has_every_tab() {
    let (b, _) = browser();
    assert_eq!(b.spaces().len(), SPACES);
    let shown: usize = b
        .spaces()
        .iter()
        .map(|s| s.pinned().len() + s.section(tandem_ui_mac::model::Section::Tabs).len())
        .sum();
    let agents: usize = b
        .spaces()
        .iter()
        .map(|s| s.section(tandem_ui_mac::model::Section::Agents).len())
        .sum();
    assert_eq!(shown + agents + b.essentials().len(), TABS);
}
