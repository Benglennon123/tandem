//! The saved browser session: spaces, tabs and sidebar state as plain data.
//!
//! [`SavedSession::capture`] copies what the human would want back after a
//! relaunch out of a [`Browser`] and [`Sidebar`]. [`SavedSession::restore`]
//! builds them again. Both are pure; `crate::store` reads and writes the file.
//!
//! Agent tabs are not saved. The agent that owned them is gone after a relaunch,
//! so there is nothing to hand them back to.
//!
//! Private windows are never saved, see [`saves_window`] and Splits
//! are not saved either: their tabs come back as plain tabs. Closed tabs are
//! saved, with wall-clock times, unless they are kept only until you quit. See
//! [`closed`].
//!
//! Default's Essentials sit at the top level and each named profile keeps its
//! own grid in its profile entry. Folders belong
//! to a space's Pinned section or tab list.

pub mod closed;

use serde::{Deserialize, Serialize};
use tandem_core::{SessionId, SpaceKey, TabId};

use self::closed::SavedClosed;

use super::browser::{Browser, Section, Space};
use super::sidebar::{Sidebar, SidebarMode};
use super::windows::WindowKind;

/// Format version written to the file. Bump it when the shape changes, and
/// teach [`SavedSession::migrate`] the step from the version before.
///
/// - 1: spaces, pinned tabs and tabs, sidebar, typed URLs.
/// - 2: pinned tabs remember the page they were pinned on, `pinned_url`.
/// - 3: the window's Essentials, folders in the Pinned section, and an Essential
///   as a space's active tab.
/// - 4: named profiles, and the profile each space loads in.
/// - 5: folders in the tab list too. A tab there names its folder by index.
/// - 6: closed tabs, so the Closed list survives a relaunch.
/// - 7: every normal window, not only the first, in `windows`.
/// - 8: each named profile's own Essentials, in its profile. The top-level
///   `essentials` are Default's.
pub const VERSION: u32 = 8;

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
    /// Index of its folder in the space's `folders`. Missing before version 3,
    /// and on tabs of the tab list before version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<usize>,
}

/// One folder in a space's Pinned section or tab list. Its tabs name it by
/// index, and its section is theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFolder {
    /// Display name.
    pub name: String,
    /// The folder is folded.
    #[serde(default)]
    pub collapsed: bool,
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
    /// Index of the active tab in the Essentials of the space's profile, when
    /// the space shows one. Wins over `active`. Missing before version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_essential: Option<usize>,
    /// Folded sections.
    #[serde(default)]
    pub collapsed: SavedCollapsed,
    /// Folders in sidebar order, Pinned first, then the tab list. Missing before
    /// version 3.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<SavedFolder>,
    /// The named profile the space loads in. `None` is Default. Missing before
    /// version 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<SessionId>,
    /// The space's key, which link rules name it by. A space saved without one gets
    /// a new key. Optional, so it needs no version of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<SpaceKey>,
}

/// One named profile. Its session names its cookie jar and Chromium context on
/// disk, so it must stay the same across launches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedProfile {
    /// The profile's session.
    pub session: SessionId,
    /// Display name.
    pub name: String,
    /// The profile's own Essentials in grid order. Missing before version 8.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub essentials: Vec<SavedTab>,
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
    /// The Default profile's Essentials in grid order. Before version 8, the
    /// one grid every space showed. Missing before version 3.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub essentials: Vec<SavedTab>,
    /// Named profiles in order. Missing before version 4.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<SavedProfile>,
    /// Index of the active space.
    #[serde(default)]
    pub active_space: usize,
    /// Sidebar state.
    #[serde(default)]
    pub sidebar: SavedSidebar,
    /// Typed URLs for command bar suggestions, most recent first.
    #[serde(default)]
    pub typed: Vec<String>,
    /// Closed tabs, oldest close first. A bulk close is one batch. Missing
    /// before version 6.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<Vec<SavedClosed>>,
    /// The other normal windows, in the order they opened, each saved like the
    /// first. Their own `windows` are empty. Missing before version 7.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<SavedSession>,
    /// Named profiles whose spaces are gone, as when their window closed while
    /// others stayed. The next launch deletes their cookies and storage. Only at
    /// the top level. Optional, so it needs no version of its own: an older build
    /// ignores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped_profiles: Vec<SessionId>,
}

/// True when a window of this kind is saved to the session file. A private
/// window leaves nothing on disk, so it never is.
#[must_use]
pub fn saves_window(kind: WindowKind) -> bool {
    !kind.is_private()
}

impl SavedSession {
    /// Brings a session read from an older file up to [`VERSION`].
    ///
    /// Version 1 has no pinned pages, so each pinned tab is taken to be on its
    /// pinned page: the saved URL becomes the pinned URL. Version 2 has no
    /// Essentials or folders; its fields read as empty, so the step to 3 only
    /// drops folder indexes that point nowhere. Version 3 has no profiles, so
    /// every space reads as Default; the step to 4 drops space profiles that
    /// name no saved profile. Version 4 has no folders in the tab list, so its
    /// tabs read as loose. Version 5 has no closed tabs, so its list reads empty.
    /// Version 6 saves only the first window, so it reads as one. Version 7 has
    /// one grid of Essentials, which stays Default's, so named profiles' grids
    /// read empty.
    #[must_use]
    pub fn migrate(mut self) -> Self {
        let from = self.version;
        self.windows = std::mem::take(&mut self.windows)
            .into_iter()
            .map(|mut w| {
                w.version = from;
                w.windows.clear();
                w.migrate()
            })
            .collect();
        if self.version < 2 {
            for tab in self.spaces.iter_mut().flat_map(|s| s.pinned.iter_mut()) {
                tab.pinned_url.get_or_insert_with(|| tab.url.clone());
            }
        }
        let profiles = &self.profiles;
        for space in &mut self.spaces {
            space.profile = space
                .profile
                .filter(|s| profiles.iter().any(|p| p.session == *s));
            let folders = space.folders.len();
            for tab in space.pinned.iter_mut().chain(&mut space.tabs) {
                tab.folder = tab.folder.filter(|f| *f < folders);
            }
        }
        if self.version != VERSION {
            tracing::info!(from, to = VERSION, "session migrated");
        }
        self.version = VERSION;
        self
    }

    /// Copies the parts of a browser and sidebar that survive a relaunch.
    #[must_use]
    pub fn capture(browser: &Browser, sidebar: &Sidebar) -> Self {
        let saved_tabs = |ids: &[TabId], space: Option<&Space>| -> Vec<SavedTab> {
            ids.iter()
                .filter_map(|id| browser.tab(*id))
                .map(|t| SavedTab {
                    url: t.url.clone(),
                    title: t.title.clone(),
                    pinned_url: t.pinned_url.clone(),
                    folder: space.and_then(|s| {
                        let f = s.folder_of(t.id)?;
                        s.folders().iter().position(|x| x.id() == f)
                    }),
                })
                .collect()
        };
        let spaces = browser
            .spaces()
            .iter()
            .map(|space| {
                let kept: Vec<TabId> = space.pinned().iter().chain(space.tabs()).copied().collect();
                let find = |list: &[TabId]| {
                    space
                        .active()
                        .and_then(|a| list.iter().position(|t| *t == a))
                };
                SavedSpace {
                    name: space.name().to_owned(),
                    pinned: saved_tabs(space.pinned(), Some(space)),
                    tabs: saved_tabs(space.tabs(), Some(space)),
                    active: find(&kept),
                    active_essential: find(browser.essentials_of(space.profile())),
                    collapsed: SavedCollapsed {
                        pinned: space.is_collapsed(Section::Pinned),
                        tabs: space.is_collapsed(Section::Tabs),
                        agents: space.is_collapsed(Section::Agents),
                    },
                    folders: space
                        .folders()
                        .iter()
                        .map(|f| SavedFolder {
                            name: f.name().to_owned(),
                            collapsed: f.is_collapsed(),
                        })
                        .collect(),
                    profile: space.profile(),
                    key: Some(space.key()),
                }
            })
            .collect();
        Self {
            version: VERSION,
            spaces,
            essentials: saved_tabs(browser.essentials_of(None), None),
            profiles: browser
                .profiles()
                .list()
                .iter()
                .map(|p| SavedProfile {
                    session: p.session(),
                    name: p.name().to_owned(),
                    essentials: saved_tabs(browser.essentials_of(Some(p.session())), None),
                })
                .collect(),
            active_space: browser.active_space_index(),
            sidebar: SavedSidebar {
                compact: sidebar.is_compact(),
                width: sidebar.width(),
            },
            typed: browser.typed_urls().to_vec(),
            closed: closed::save(&browser.closed_records()),
            windows: Vec::new(),
            dropped_profiles: Vec::new(),
        }
    }

    /// The dropped profiles that no window here still names.
    #[must_use]
    pub fn profiles_to_delete(&self) -> Vec<SessionId> {
        let named = |id: &SessionId| {
            std::iter::once(self)
                .chain(&self.windows)
                .any(|w| w.profiles.iter().any(|p| p.session == *id))
        };
        let mut gone = self.dropped_profiles.clone();
        gone.retain(|id| !named(id));
        gone
    }

    /// Leaves the closed tabs out, for when they are kept only until you quit.
    #[must_use]
    pub fn without_closed(mut self) -> Self {
        self.closed.clear();
        self
    }

    /// Like [`SavedSession::capture`], but `None` for a window that is never
    /// saved. See [`saves_window`].
    #[must_use]
    pub fn capture_window(kind: WindowKind, browser: &Browser, sidebar: &Sidebar) -> Option<Self> {
        saves_window(kind).then(|| Self::capture(browser, sidebar))
    }

    /// What the first window starts with at launch: the saved session restored,
    /// or a fresh browser with one space named `first_space` and the first-run
    /// sidebar when nothing was saved.
    #[must_use]
    pub fn restore_or_first_run(saved: Option<&Self>, first_space: &str) -> (Browser, Sidebar) {
        saved.map_or_else(
            || (Browser::new(first_space), Sidebar::first_run()),
            Self::restore,
        )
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
        for profile in &self.profiles {
            browser.restore_profile(profile.session, &profile.name);
        }
        let grids = std::iter::once((None, &self.essentials)).chain(
            self.profiles
                .iter()
                .map(|p| (Some(p.session), &p.essentials)),
        );
        let essentials: Vec<(Option<SessionId>, Vec<TabId>)> = grids
            .map(|(profile, tabs)| (profile, restore_grid(&mut browser, self, profile, tabs)))
            .collect();
        let grid_of = |profile: Option<SessionId>| {
            essentials
                .iter()
                .find(|(p, _)| *p == profile)
                .map_or(&[][..], |(_, ids)| ids.as_slice())
        };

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
            browser.restore_space_profile(space_id, saved.profile);
            if let Some(key) = saved.key {
                browser.restore_space_key(space_id, key);
            }
            restore_folders(&mut browser, saved, &ids);
            browser.switch_space(index);
            let active = saved
                .active_essential
                .and_then(|i| grid_of(saved.profile).get(i))
                .or_else(|| saved.active.and_then(|i| ids.get(i)));
            if let Some(id) = active {
                let _ = browser.activate(*id);
            }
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
        browser.restore_closed(closed::restore(&self.closed));

        let mut sidebar = Sidebar::default();
        sidebar.set_width(self.sidebar.width);
        if self.sidebar.compact != (sidebar.mode() == SidebarMode::Compact) {
            sidebar.toggle_compact();
        }
        (browser, sidebar)
    }

    /// Builds every saved window: this one first, then [`SavedSession::windows`]
    /// in order.
    #[must_use]
    pub fn restore_windows(&self) -> Vec<(Browser, Sidebar)> {
        std::iter::once(self)
            .chain(&self.windows)
            .map(Self::restore)
            .collect()
    }

    /// Total number of saved tabs across every window, space and the Essentials.
    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.essentials.len()
            + self
                .profiles
                .iter()
                .map(|p| p.essentials.len())
                .sum::<usize>()
            + self
                .spaces
                .iter()
                .map(|s| s.pinned.len() + s.tabs.len())
                .sum::<usize>()
            + self.windows.iter().map(Self::tab_count).sum::<usize>()
    }
}

/// Opens a profile's saved Essentials and returns their new IDs in grid order.
/// A full grid sends the rest to Pinned in the first space of that profile, or
/// the first space, so none is lost.
fn restore_grid(
    browser: &mut Browser,
    saved: &SavedSession,
    profile: Option<SessionId>,
    tabs: &[SavedTab],
) -> Vec<TabId> {
    let mut ids = Vec::with_capacity(tabs.len());
    for tab in tabs {
        if let Some(id) = browser.add_essential_page_to(profile, tab.url.clone(), tab.title.clone())
        {
            if let Some(pinned) = &tab.pinned_url {
                let _ = browser.set_pinned_url(id, pinned.clone());
            }
            ids.push(id);
            continue;
        }
        let home = saved
            .spaces
            .iter()
            .position(|s| s.profile == profile)
            .unwrap_or(0);
        if let Some(space) = browser.spaces().get(home).map(Space::id) {
            let _ = browser.add_tab(
                space,
                Section::Pinned,
                tab.url.clone(),
                tab.title.clone(),
                false,
            );
        }
    }
    ids
}

/// Makes a space's saved folders again from its restored tabs, pinned tabs
/// first, then the tab list, in order. `ids` are those tabs' new IDs. A folder
/// takes the section of its first tab.
fn restore_folders(browser: &mut Browser, saved: &SavedSpace, ids: &[TabId]) {
    let tabs: Vec<(Section, &SavedTab)> = saved
        .pinned
        .iter()
        .map(|t| (Section::Pinned, t))
        .chain(saved.tabs.iter().map(|t| (Section::Tabs, t)))
        .collect();
    for (index, folder) in saved.folders.iter().enumerate() {
        let members: Vec<(Section, TabId)> = tabs
            .iter()
            .zip(ids)
            .filter(|((_, t), _)| t.folder == Some(index))
            .map(|((section, _), id)| (*section, *id))
            .collect();
        let Some((section, _)) = members.first().copied() else {
            continue;
        };
        let members: Vec<TabId> = members
            .into_iter()
            .filter(|(s, _)| *s == section)
            .map(|(_, id)| id)
            .collect();
        if let Ok(Some(id)) = browser.new_folder(&members, section, Some(&folder.name))
            && folder.collapsed
        {
            browser.toggle_folder(id);
        }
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
                    folder: None,
                }],
                active: Some(9),
                active_essential: None,
                collapsed: SavedCollapsed::default(),
                folders: vec![],
                profile: None,
                key: None,
            }],
            essentials: vec![],
            profiles: vec![],
            active_space: 4,
            sidebar: SavedSidebar::default(),
            typed: vec![],
            closed: vec![],
            windows: vec![],
            dropped_profiles: vec![],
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
    fn space_keys_survive_a_rename_and_a_round_trip() {
        let mut b = Browser::new("Personal");
        let work = b.new_space("Work");
        let keys: Vec<_> = b.spaces().iter().map(Space::key).collect();
        assert_ne!(keys[0], keys[1]);
        b.rename_space(work, "Office");
        let json = serde_json::to_string(&SavedSession::capture(&b, &Sidebar::default())).unwrap();
        let saved: SavedSession = serde_json::from_str(&json).unwrap();
        let (after, _) = saved.restore();
        assert_eq!(after.space_with_key(keys[0]), Some(0));
        assert_eq!(after.space_with_key(keys[1]), Some(1));
        assert_eq!(after.spaces()[1].name(), "Office");

        // A file from before keys: every space gets one, and keeps it from then on.
        let mut older = saved;
        for space in &mut older.spaces {
            space.key = None;
        }
        let (b, sidebar) = older.restore();
        assert_eq!(b.space_with_key(keys[1]), None);
        let (again, _) = SavedSession::capture(&b, &sidebar).restore();
        assert_eq!(again.space_with_key(b.spaces()[1].key()), Some(1));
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
    fn essentials_and_folders_survive_a_round_trip() {
        let mut b = Browser::new("Personal");
        let mail = b.open_tab("https://mail.test/", "Mail");
        let a = b.open_tab("https://a.test/", "A");
        let c = b.open_tab("https://c.test/", "C");
        let loose = b.open_tab("https://loose.test/", "Loose");
        b.set_pinned(loose, true).unwrap();
        b.add_essential(mail, 0).unwrap();
        b.set_url(mail, "https://mail.test/thread").unwrap();
        let f = b
            .new_folder(&[a, c], Section::Pinned, Some("Trip"))
            .unwrap()
            .unwrap();
        b.toggle_folder(f);
        let work = b.add_space("Work");
        b.switch_space(1);
        b.activate(mail).unwrap();
        b.switch_space(0);
        b.activate(c).unwrap();

        let saved = SavedSession::capture(&b, &Sidebar::default());
        assert_eq!(saved.tab_count(), 4);
        let json = serde_json::to_string(&saved).unwrap();
        let loaded: SavedSession = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, saved);
        let (after, _) = loaded.restore();

        let e = after.essentials();
        assert_eq!(urls(&after, e), ["https://mail.test/thread"]);
        let t = after.tab(e[0]).unwrap();
        assert_eq!(t.pinned_url.as_deref(), Some("https://mail.test/"));
        let home = &after.spaces()[0];
        assert_eq!(
            urls(&after, home.pinned()),
            ["https://loose.test/", "https://a.test/", "https://c.test/"]
        );
        assert_eq!(home.folders().len(), 1);
        let folder = &home.folders()[0];
        assert_eq!(folder.name(), "Trip");
        assert!(folder.is_collapsed());
        assert_eq!(
            urls(&after, folder.tabs()),
            ["https://a.test/", "https://c.test/"]
        );
        assert_eq!(after.active_tab().map(|t| t.title.as_str()), Some("C"));
        let work_after = after.space(after.spaces()[1].id()).unwrap();
        assert_eq!(work_after.active(), Some(e[0]));
        assert_eq!(after.space(work).map(Space::name), Some("Work"));
        assert_eq!(SavedSession::capture(&after, &Sidebar::default()), saved);
    }

    #[test]
    fn version_two_files_migrate_to_the_current_version() {
        let json = r#"{"version":2,"spaces":[{"name":"Home",
            "pinned":[{"url":"https://mail.test/x","title":"Mail","pinned_url":"https://mail.test/"}],
            "tabs":[{"url":"https://x.test/"}],"active":1}],
            "active_space":0,"sidebar":{"compact":false,"width":260.0},"typed":["https://t.test/"]}"#;
        let saved: SavedSession = serde_json::from_str(json).unwrap();
        assert!(saved.essentials.is_empty());
        assert!(saved.spaces[0].folders.is_empty());
        let saved = saved.migrate();
        assert_eq!(saved.version, VERSION);
        let (b, sidebar) = saved.restore();
        assert!(b.essentials().is_empty());
        assert!(b.active_space().folders().is_empty());
        let mail = b.tab(b.active_space().pinned()[0]).unwrap();
        assert!(mail.left_pinned_page());
        assert_eq!(
            b.active_tab().map(|t| t.url.as_str()),
            Some("https://x.test/")
        );
        assert!((sidebar.width() - 260.0).abs() < f64::EPSILON);
        let out = serde_json::to_string(&SavedSession::capture(&b, &sidebar)).unwrap();
        assert!(out.contains(&format!(r#""version":{VERSION}"#)));
        assert!(
            !out.contains("essentials"),
            "empty fields stay out of the file"
        );
    }

    #[test]
    fn stray_folder_indexes_are_dropped() {
        let json = r#"{"version":3,"spaces":[{"name":"Home",
            "pinned":[{"url":"https://a.test/","folder":4}]}]}"#;
        let saved = serde_json::from_str::<SavedSession>(json)
            .unwrap()
            .migrate();
        assert_eq!(saved.spaces[0].pinned[0].folder, None);
        let (b, _) = saved.restore();
        assert!(b.active_space().folders().is_empty());
    }

    #[test]
    fn folders_in_the_tab_list_survive_a_round_trip() {
        let mut b = Browser::new("Personal");
        let pin = b.open_tab("https://pin.test/", "Pin");
        b.open_tab("https://loose.test/", "Loose");
        let a = b.open_tab("https://a.test/", "A");
        let c = b.open_tab("https://c.test/", "C");
        b.set_pinned(pin, true).unwrap();
        b.new_folder(&[pin], Section::Pinned, Some("Kept")).unwrap();
        let f = b
            .new_folder(&[a, c], Section::Tabs, Some("Shop"))
            .unwrap()
            .unwrap();
        b.toggle_folder(f);
        b.activate(c).unwrap();

        let saved = SavedSession::capture(&b, &Sidebar::default());
        let space = &saved.spaces[0];
        let folders: Vec<_> = space.tabs.iter().map(|t| t.folder).collect();
        assert_eq!(folders, [None, Some(1), Some(1)]);
        assert_eq!(space.pinned[0].folder, Some(0));
        let (after, _) = saved.restore();
        let home = after.active_space();
        assert_eq!(urls(&after, home.tabs()).len(), 3);
        let shop = &home.folders()[1];
        assert_eq!(
            (shop.name(), shop.section(), shop.is_collapsed()),
            ("Shop", Section::Tabs, true)
        );
        assert_eq!(after.active_tab().map(|t| t.title.as_str()), Some("C"));
        assert!(
            after
                .tab(home.tabs()[0])
                .is_some_and(|t| t.url.contains("loose"))
        );
        assert_eq!(SavedSession::capture(&after, &Sidebar::default()), saved);
    }

    #[test]
    fn version_three_spaces_migrate_to_default() {
        let json = r#"{"version":3,"spaces":[{"name":"Home",
            "tabs":[{"url":"https://x.test/"}]},{"name":"Work"}]}"#;
        let saved: SavedSession = serde_json::from_str(json).unwrap();
        assert!(saved.profiles.is_empty());
        let saved = saved.migrate();
        assert_eq!(saved.version, VERSION);
        assert!(saved.spaces.iter().all(|s| s.profile.is_none()));
        let (b, _) = saved.restore();
        assert!(b.profiles().list().is_empty());
        assert!(b.spaces().iter().all(|s| s.profile().is_none()));
        let out = serde_json::to_string(&SavedSession::capture(&b, &Sidebar::default())).unwrap();
        assert!(!out.contains("profile"), "Default stays out of the file");
    }

    #[test]
    fn space_profiles_survive_a_round_trip() {
        let mut b = Browser::new("Personal");
        let space = b.new_space("Work");
        b.new_space("Side project");
        let work = b.space(space).unwrap().profile().unwrap();
        b.switch_space(1);
        b.open_tab("https://work.test/", "Work");
        let saved = SavedSession::capture(&b, &Sidebar::default());
        let json = serde_json::to_string(&saved).unwrap();
        let (after, _) = serde_json::from_str::<SavedSession>(&json)
            .unwrap()
            .migrate()
            .restore();
        assert_eq!(after.profiles(), b.profiles());
        assert_eq!(after.spaces()[0].profile(), None);
        assert_eq!(after.spaces()[1].profile(), Some(work));
        let tab = after.spaces()[1].tabs()[0];
        assert_eq!(after.profile_of(tab), Some(work));
        assert_eq!(SavedSession::capture(&after, &Sidebar::default()), saved);
    }

    #[test]
    fn space_profiles_naming_no_profile_fall_back_to_default() {
        let stray = SessionId::new();
        let json = format!(
            r#"{{"version":4,"profiles":[],"spaces":[{{"name":"Work","profile":"{stray}"}}]}}"#
        );
        let saved = serde_json::from_str::<SavedSession>(&json)
            .unwrap()
            .migrate();
        assert_eq!(saved.spaces[0].profile, None);
        let (b, _) = saved.restore();
        assert_eq!(b.active_space().profile(), None);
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

    #[test]
    fn closed_tabs_survive_a_round_trip_unless_left_out() {
        let (mut b, sidebar) = sample();
        let tab = b.open_tab("https://closed.test/", "Closed");
        b.close(tab).unwrap();
        let saved = SavedSession::capture(&b, &sidebar);
        assert_eq!(saved.closed.len(), 1);
        let (restored, _) = saved.restore();
        let entries = restored.closed_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].url, "https://closed.test/");
        assert_eq!(saved.clone().without_closed().closed.len(), 0);
        let json = serde_json::to_string(&saved).unwrap();
        let back: SavedSession = serde_json::from_str(&json).unwrap();
        assert_eq!(back, saved);
    }
}
