//! Generates browsers by applying random human and agent actions.

use tandem_core::{Control, TabId};
use tandem_ui_mac::model::{Browser, Section, Sidebar, WindowKind};

/// xorshift64*: tiny, deterministic and good enough to pick actions.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }

    pub(crate) fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> Option<T> {
        (!items.is_empty()).then(|| items[self.below(items.len())])
    }
}

/// Titles that stress the JSON: quotes, escapes, non-ASCII and the empty title.
pub(crate) const TITLES: [&str; 7] = [
    "",
    "Mail",
    "Docs \"draft\"",
    "Café é ü",
    "a\\b/c",
    "日本語",
    "tab\twith\nlines",
];

/// Builds the URLs the generator uses. Each kind of tab gets its own host, so a
/// saved file can be searched for tabs that must not be in it.
pub(crate) struct Urls {
    pub(crate) next: usize,
}

impl Urls {
    pub(crate) fn make(&mut self, host: &str) -> String {
        self.next += 1;
        format!("https://{host}.test/{}?q={}#f", self.next, self.next % 3)
    }
}

/// Human tabs in the active space's Pinned and Tabs sections, and the Essentials.
pub(crate) fn human_tabs(b: &Browser) -> Vec<TabId> {
    let space = b.active_space();
    space
        .pinned()
        .iter()
        .chain(space.tabs())
        .chain(b.essentials())
        .copied()
        .collect()
}

pub(crate) fn agent_tabs(b: &Browser) -> Vec<TabId> {
    b.tabs()
        .filter(|t| t.agent.is_some())
        .map(|t| t.id)
        .collect()
}

pub(crate) fn any_tab(b: &Browser) -> Vec<TabId> {
    b.tabs().map(|t| t.id).collect()
}

/// Applies one random action to the main window. Actions the model refuses are
/// skipped, as they would be from the UI.
pub(crate) fn act(b: &mut Browser, sidebar: &mut Sidebar, rng: &mut Rng, urls: &mut Urls) {
    let title = TITLES[rng.below(TITLES.len())];
    match rng.below(22) {
        0..=2 => {
            b.open_tab(urls.make("human"), title);
        }
        3 => {
            let spaces: Vec<_> = b.spaces().iter().map(|s| s.id()).collect();
            if let Some(space) = rng.pick(&spaces) {
                let section = if rng.chance(50) {
                    Section::Pinned
                } else {
                    Section::Tabs
                };
                let _ = b.add_tab(space, section, urls.make("human"), title, rng.chance(50));
            }
        }
        4 | 5 => {
            b.open_agent_tab(["claude", "codex"][rng.below(2)], urls.make("agent"), title);
        }
        6 => {
            // The human takes over an agent tab. It is still the agent's tab.
            if let Some(tab) = rng.pick(&agent_tabs(b)) {
                let _ = b.set_control(tab, Control::Human);
            }
        }
        7 | 8 => {
            if let Some(tab) = rng.pick(&human_tabs(b)) {
                let _ = b.set_pinned(tab, rng.chance(75));
            }
        }
        9 => {
            // Wander off the pinned page, or onto another page in a loose tab.
            if let Some(tab) = rng.pick(&any_tab(b)) {
                let host = if b.tab(tab).is_some_and(|t| t.agent.is_some()) {
                    "agent"
                } else {
                    "human"
                };
                let _ = b.set_url(tab, urls.make(host));
            }
        }
        10 => {
            if let Some(tab) = rng.pick(&human_tabs(b)) {
                let at = rng.below(b.essentials().len() + 1);
                let _ = b.add_essential(tab, at);
            }
        }
        11 => {
            let section = if rng.chance(50) {
                Section::Pinned
            } else {
                Section::Tabs
            };
            let list = b.active_space().section(section).to_vec();
            let take = 1 + rng.below(list.len().max(1));
            let start = rng.below(list.len().max(1));
            let tabs: Vec<_> = list.iter().skip(start).take(take).copied().collect();
            if let Ok(Some(folder)) = b.new_folder(
                &tabs,
                section,
                Some(TITLES[1 + rng.below(TITLES.len() - 1)]),
            ) && rng.chance(40)
            {
                b.toggle_folder(folder);
            }
        }
        12 => {
            if let Some(tab) = rng.pick(&human_tabs(b)) {
                let _ = b.split_with_partner(tab);
            }
        }
        13 => {
            // Auto-archive: loose tabs close into the closed tabs list. They get
            // their own host first so the test can tell they never come back.
            let space = b.active_space();
            let loose: Vec<_> = space
                .tabs()
                .iter()
                .copied()
                .filter(|t| space.folder_of(*t).is_none())
                .collect();
            let due: Vec<_> = loose.into_iter().filter(|_| rng.chance(40)).collect();
            for tab in &due {
                let _ = b.set_url(*tab, urls.make("archived"));
            }
            b.close_many(&due);
        }
        14 => {
            if let Some(tab) = rng.pick(&any_tab(b)) {
                let _ = b.close_tab(tab);
            }
        }
        15 | 16 => {
            if let Some(tab) = rng.pick(&any_tab(b)) {
                let _ = b.activate(tab);
            }
        }
        17 => {
            if rng.chance(50) || b.profiles().list().is_empty() {
                let name = ["Work", "Side", "Café"][rng.below(3)];
                let profile = b.add_profile(name);
                if rng.chance(70) {
                    let space = b.new_space(name);
                    let _ = b.set_space_profile(space, profile);
                }
            } else {
                let space = b.active_space().id();
                let profiles: Vec<_> = b
                    .profiles()
                    .list()
                    .iter()
                    .map(|p| Some(p.session()))
                    .collect();
                let profile = rng.pick(&profiles).flatten();
                let _ = b.set_space_profile(space, if rng.chance(25) { None } else { profile });
            }
        }
        18 => {
            if rng.chance(50) {
                b.add_space(["Reading", "Trip", "Ünï"][rng.below(3)]);
            } else {
                b.switch_space(rng.below(b.spaces().len()));
            }
        }
        19 => {
            let section = [Section::Pinned, Section::Tabs, Section::Agents][rng.below(3)];
            b.toggle_collapsed(section);
        }
        20 => {
            if let Some(tab) = rng.pick(&any_tab(b)) {
                let spaces: Vec<_> = b.spaces().iter().map(|s| s.id()).collect();
                if rng.chance(50) {
                    let section = b.position(tab).map_or(Section::Tabs, |(s, _)| s);
                    let _ = b.move_to(tab, section, rng.below(6));
                } else if let Some(to) = rng.pick(&spaces) {
                    let _ = b.move_to_space(tab, to);
                }
            }
        }
        _ => {
            if rng.chance(50) {
                b.record_typed(urls.make("typed"));
            } else if rng.chance(50) {
                sidebar.toggle_compact();
            } else {
                // Any width, even out of range: the sidebar clamps it.
                sidebar.set_width(100.0 + (rng.next() % 4000) as f64 / 10.0);
            }
        }
    }
}

/// The other windows open beside the main one, with tabs on their own hosts.
pub(crate) fn other_windows(rng: &mut Rng, urls: &mut Urls) -> Vec<(WindowKind, Browser)> {
    (0..rng.below(4))
        .map(|_| {
            let private = rng.chance(50);
            let (kind, name, host) = if private {
                (WindowKind::Private, "Private", "private")
            } else {
                (WindowKind::Normal, "Personal", "other-window")
            };
            let mut b = Browser::new(name);
            for _ in 0..1 + rng.below(4) {
                b.open_tab(urls.make(host), "Elsewhere");
            }
            if !private && rng.chance(50) {
                b.open_agent_tab("claude", urls.make("agent"), "");
            }
            (kind, b)
        })
        .collect()
}
