//! The saved browser session: spaces, tabs and sidebar state as plain data.
//!
//! [`SavedSession::capture`] copies what the human would want back after a
//! relaunch out of a [`Browser`] and [`Sidebar`]. [`SavedSession::restore`]
//! builds them again. Both are pure; `crate::store` reads and writes the file.
//!
//! Agent tabs are not saved. The agent that owned them is gone after a relaunch,
//! so there is nothing to hand them back to. See ADR 0007.

use serde::{Deserialize, Serialize};
use tandem_core::TabId;

use super::browser::{Browser, Section};
use super::sidebar::{Sidebar, SidebarMode};

/// Format version written to the file. Bump it when the shape changes, and
/// teach [`SavedSession::migrate`] the step from the version before.
///
/// - 1: spaces, pinned tabs and tabs, sidebar, typed URLs.
/// - 2: pinned tabs remember the page they were pinned on, `pinned_url`.
pub const VERSION: u32 = 2;

/// Oldest version [`SavedSession::migrate`] still reads.
pub const OLDEST_VERSION: u32 = 1;

/// Name of the first space when a saved session has none.
const FALLBACK_SPACE: &str = "Personal";

/// One saved tab. Tab IDs are not saved: the broker hands out new ones each launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    /// The tab's URL.
    pub url: String,
    /// The tab's title, shown in the sidebar until the page loads.
    #[serde(default)]
    pub title: String,
    /// Pinned tabs only: the page it was pinned on.
    /// Missing in version 1 files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_url: Option<String>,
}

/// Which sections of a space are folded away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SavedCollapsed {
    /// The pinned group is folded.
    #[serde(default)]
    pub pinned: bool,
    /// The tab group is folded.
    #[serde(default)]
    pub tabs: bool,
    /// The agent group is folded.
    #[serde(default)]
    pub agents: bool,
}

/// One saved space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSpace {
    /// Display name.
    pub name: String,
    /// Pinned tabs in order.
    #[serde(default)]
    pub pinned: Vec<SavedTab>,
    /// The human's tabs in order.
    #[serde(default)]
    pub tabs: Vec<SavedTab>,
    /// Index of the active tab, counting pinned tabs first, then tabs.
    #[serde(default)]
    pub active: Option<usize>,
    /// Folded sections.
    #[serde(default)]
    pub collapsed: SavedCollapsed,
}

/// Sidebar state worth keeping: compact or expanded, and width. Not the peek.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedSidebar {
    /// The sidebar is in compact mode.
    #[serde(default)]
    pub compact: bool,
    /// Sidebar width in points.
    pub width: f64,
}

impl Default for SavedSidebar {
    fn default() -> Self {
        let sidebar = Sidebar::default();
        Self {
            compact: sidebar.is_compact(),
            width: sidebar.width(),
        }
    }
}

/// Everything saved between launches. This is the file's top-level shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSession {
    /// Format version. Always [`VERSION`] when written.
    pub version: u32,
    /// Spaces in order.
    pub spaces: Vec<SavedSpace>,
    /// Index of the active space.
    #[serde(default)]
    pub active_space: usize,
    /// Sidebar state.
    #[serde(default)]
    pub sidebar: SavedSidebar,
    /// Typed URLs for command bar suggestions, most recent first.
    #[serde(default)]
    pub typed: Vec<String>,
}

impl SavedSession {
    /// Brings a session read from an older file up to [`VERSION`].
    ///
    /// Version 1 has no pinned pages, so each pinned tab is taken to be on its
    /// pinned page: the saved URL becomes the pinned URL.
    #[must_use]
    pub fn migrate(mut self) -> Self {
        if self.version < 2 {
            for tab in self.spaces.iter_mut().flat_map(|s| s.pinned.iter_mut()) {
                tab.pinned_url.get_or_insert_with(|| tab.url.clone());
            }
        }
        if self.version != VERSION {
            tracing::info!(from = self.version, to = VERSION, "session migrated");
        }
        self.version = VERSION;
        self
    }

    /// Copies the parts of a browser and sidebar that survive a relaunch.
    #[must_use]
    pub fn capture(browser: &Browser, sidebar: &Sidebar) -> Self {
        let saved_tabs = |ids: &[TabId]| -> Vec<SavedTab> {
            ids.iter()
                .filter_map(|id| browser.tab(*id))
                .map(|t| SavedTab {
                    url: t.url.clone(),
                    title: t.title.clone(),
                    pinned_url: t.pinned_url.clone(),
                })
                .collect()
        };
        let spaces = browser
            .spaces()
            .iter()
            .map(|space| {
                let kept: Vec<TabId> = space.pinned().iter().chain(space.tabs()).copied().collect();
                SavedSpace {
                    name: space.name().to_owned(),
                    pinned: saved_tabs(space.pinned()),
                    tabs: saved_tabs(space.tabs()),
                    active: space
                        .active()
                        .and_then(|a| kept.iter().position(|t| *t == a)),
                    collapsed: SavedCollapsed {
                        pinned: space.is_collapsed(Section::Pinned),
                        tabs: space.is_collapsed(Section::Tabs),
                        agents: space.is_collapsed(Section::Agents),
                    },
                }
            })
            .collect();
        Self {
            version: VERSION,
            spaces,
            active_space: browser.active_space_index(),
            sidebar: SavedSidebar {
                compact: sidebar.is_compact(),
                width: sidebar.width(),
            },
            typed: browser.typed_urls().to_vec(),
        }
    }

    /// Builds a browser and sidebar from the saved session.
    ///
    /// Tabs get fresh IDs. Each space's active tab is the one saved, or its first
    /// tab when the saved one was an agent tab. Out of range indexes are clamped.
    #[must_use]
    pub fn restore(&self) -> (Browser, Sidebar) {
        let mut spaces = self.spaces.iter();
        let first = spaces.next().map_or(FALLBACK_SPACE, |s| s.name.as_str());
        let mut browser = Browser::new(first);
        for space in spaces {
            browser.add_space(space.name.clone());
        }

        for (index, saved) in self.spaces.iter().enumerate() {
            let Some(space_id) = browser.spaces().get(index).map(|s| s.id()) else {
                continue;
            };
            let mut ids = Vec::with_capacity(saved.pinned.len() + saved.tabs.len());
            let sections = [
                (Section::Pinned, &saved.pinned),
                (Section::Tabs, &saved.tabs),
            ];
            for (section, tabs) in sections {
                for tab in tabs {
                    // The space exists, so this cannot fail.
                    if let Ok(id) = browser.add_tab(
                        space_id,
                        section,
                        tab.url.clone(),
                        tab.title.clone(),
                        false,
                    ) {
                        if let Some(pinned) = &tab.pinned_url {
                            let _ = browser.set_pinned_url(id, pinned.clone());
                        }
                        ids.push(id);
                    }
                }
            }
            if let Some(id) = saved.active.and_then(|i| ids.get(i)) {
                let _ = browser.activate(*id);
            }
            browser.switch_space(index);
            let collapsed = [
                (Section::Pinned, saved.collapsed.pinned),
                (Section::Tabs, saved.collapsed.tabs),
                (Section::Agents, saved.collapsed.agents),
            ];
            for (section, folded) in collapsed {
                if browser.active_space().is_collapsed(section) != folded {
                    browser.toggle_collapsed(section);
                }
            }
        }
        let last = browser.spaces().len() - 1;
        browser.switch_space(self.active_space.min(last));

        for url in self.typed.iter().rev() {
            browser.record_typed(url.clone());
        }

        let mut sidebar = Sidebar::default();
        sidebar.set_width(self.sidebar.width);
        if self.sidebar.compact != (sidebar.mode() == SidebarMode::Compact) {
            sidebar.toggle_compact();
        }
        (browser, sidebar)
    }

    /// Total number of saved tabs across every space.
    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.spaces
            .iter()
            .map(|s| s.pinned.len() + s.tabs.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A browser with two spaces, pinned tabs, an agent tab and a folded section.
    fn sample() -> (Browser, Sidebar) {
        let mut b = Browser::new("Personal");
        let mail = b.open_tab("https://mail.test/", "Mail");
        b.open_tab("https://news.test/", "News");
        let docs = b.open_tab("https://docs.test/", "Docs");
        b.set_pinned(mail, true).unwrap();
        b.open_agent_tab("claude", "https://agent.test/", "Agent work");
        b.activate(docs).unwrap();
        b.toggle_collapsed(Section::Pinned);

        let work = b.add_space("Work");
        let a = b
            .add_tab(work, Section::Tabs, "https://a.test/", "A", false)
            .unwrap();
        b.add_tab(work, Section::Tabs, "https://b.test/", "B", true)
            .unwrap();
        b.activate(a).unwrap();
        b.record_typed("https://old.test/");
        b.record_typed("https://new.test/");

        let mut sidebar = Sidebar::default();
        sidebar.toggle_compact();
        sidebar.set_width(300.0);
        (b, sidebar)
    }

    fn urls(b: &Browser, ids: &[TabId]) -> Vec<String> {
        ids.iter()
            .map(|id| b.tab(*id).unwrap().url.clone())
            .collect()
    }

    #[test]
    fn round_trip_keeps_spaces_tabs_and_sidebar() {
        let (before, sidebar) = sample();
        let saved = SavedSession::capture(&before, &sidebar);
        let json = serde_json::to_string(&saved).unwrap();
        let loaded: SavedSession = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, saved);

        let (after, sidebar) = loaded.restore();
        assert!(sidebar.is_compact());
        assert!((sidebar.width() - 300.0).abs() < f64::EPSILON);

        let names: Vec<_> = after.spaces().iter().map(|s| s.name()).collect();
        assert_eq!(names, ["Personal", "Work"]);
        assert_eq!(after.active_space().name(), "Work");
        assert_eq!(after.active_tab().map(|t| t.title.as_str()), Some("A"));

        let home = &after.spaces()[0];
        assert_eq!(urls(&after, home.pinned()), ["https://mail.test/"]);
        assert_eq!(
            urls(&after, home.tabs()),
            ["https://news.test/", "https://docs.test/"]
        );
        let home_active = home.active().and_then(|id| after.tab(id));
        assert_eq!(home_active.map(|t| t.title.as_str()), Some("Docs"));
        assert!(home.is_collapsed(Section::Pinned));
        assert!(!home.is_collapsed(Section::Tabs));

        let work = &after.spaces()[1];
        assert_eq!(
            urls(&after, work.tabs()),
            ["https://a.test/", "https://b.test/"]
        );
        assert!(!work.is_collapsed(Section::Pinned));

        assert_eq!(
            after.typed_urls(),
            ["https://new.test/", "https://old.test/"]
        );
        assert_eq!(SavedSession::capture(&after, &sidebar), saved);
    }

    #[test]
    fn agent_tabs_are_dropped() {
        let (before, sidebar) = sample();
        let saved = SavedSession::capture(&before, &sidebar);
        assert_eq!(saved.tab_count(), 5);
        let (after, _) = saved.restore();
        assert!(after.tabs().all(|t| t.agent.is_none()));
        assert!(after.tabs().all(|t| t.url != "https://agent.test/"));
        assert!(after.spaces()[0].section(Section::Agents).is_empty());
    }

    #[test]
    fn active_agent_tab_falls_back_to_the_first_tab() {
        let mut b = Browser::new("Personal");
        b.open_tab("https://one.test/", "One");
        b.open_tab("https://two.test/", "Two");
        let agent = b.open_agent_tab("claude", "https://agent.test/", "");
        b.activate(agent).unwrap();
        let saved = SavedSession::capture(&b, &Sidebar::default());
        assert_eq!(saved.spaces[0].active, None);
        let (after, _) = saved.restore();
        assert_eq!(after.active_tab().map(|t| t.title.as_str()), Some("One"));
    }

    #[test]
    fn empty_or_out_of_range_sessions_still_restore() {
        let saved = SavedSession {
            version: VERSION,
            spaces: vec![SavedSpace {
                name: "Solo".into(),
                pinned: vec![],
                tabs: vec![SavedTab {
                    url: "https://x.test/".into(),
                    title: String::new(),
                    pinned_url: None,
                }],
                active: Some(9),
                collapsed: SavedCollapsed::default(),
            }],
            active_space: 4,
            sidebar: SavedSidebar::default(),
            typed: vec![],
        };
        let (b, sidebar) = saved.restore();
        assert_eq!(b.spaces().len(), 1);
        assert_eq!(b.active_space_index(), 0);
        assert_eq!(
            b.active_tab().map(|t| t.url.as_str()),
            Some("https://x.test/")
        );
        assert!(!sidebar.is_compact());

        let none = SavedSession {
            spaces: vec![],
            ..saved
        };
        let (b, _) = none.restore();
        assert_eq!(b.active_space().name(), FALLBACK_SPACE);
        assert!(b.active_tab().is_none());
    }

    #[test]
    fn pinned_pages_survive_a_round_trip() {
        let mut b = Browser::new("Personal");
        let mail = b.open_tab("https://mail.test/inbox", "Inbox");
        b.set_pinned(mail, true).unwrap();
        b.set_url(mail, "https://mail.test/settings").unwrap();
        let saved = SavedSession::capture(&b, &Sidebar::default());
        let json = serde_json::to_string(&saved).unwrap();
        assert!(json.contains(r#""pinned_url":"https://mail.test/inbox""#));
        let (after, _) = serde_json::from_str::<SavedSession>(&json)
            .unwrap()
            .restore();
        let t = after.tab(after.spaces()[0].pinned()[0]).unwrap();
        assert_eq!(t.url, "https://mail.test/settings");
        assert_eq!(t.pinned_url.as_deref(), Some("https://mail.test/inbox"));
        assert!(t.left_pinned_page());
    }

    #[test]
    fn version_one_pinned_tabs_pin_their_saved_page() {
        let json = r#"{"version":1,"spaces":[{"name":"Home",
            "pinned":[{"url":"https://mail.test/","title":"Mail"}],
            "tabs":[{"url":"https://x.test/"}]}]}"#;
        let saved: SavedSession = serde_json::from_str(json).unwrap();
        assert_eq!(saved.spaces[0].pinned[0].pinned_url, None);
        let saved = saved.migrate();
        assert_eq!(saved.version, VERSION);
        assert_eq!(
            saved.spaces[0].pinned[0].pinned_url.as_deref(),
            Some("https://mail.test/")
        );
        assert_eq!(saved.spaces[0].tabs[0].pinned_url, None);
        let (b, _) = saved.restore();
        let mail = b.tab(b.spaces()[0].pinned()[0]).unwrap();
        assert!(!mail.left_pinned_page());
    }

    #[test]
    fn missing_optional_fields_use_defaults() {
        let json = r#"{"version":1,"spaces":[{"name":"Home","tabs":[{"url":"https://x.test/"}]}]}"#;
        let saved: SavedSession = serde_json::from_str(json).unwrap();
        assert_eq!(saved.sidebar, SavedSidebar::default());
        let (b, _) = saved.restore();
        assert_eq!(
            b.active_tab().map(|t| t.url.as_str()),
            Some("https://x.test/")
        );
    }
}
