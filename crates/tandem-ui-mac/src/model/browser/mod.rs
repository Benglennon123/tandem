//! Spaces and tabs as the human sees them in the sidebar.
//!
//! A [`Browser`] holds spaces. Each [`Space`] sorts its tabs into groups, the
//! [`Section`]s: pinned, tabs and agents, each in its own order and each
//! collapsible. Above them sit the Essentials of the space's profile, the same
//! tiles in every space of that profile. A space has one active tab, which may be an Essential. Closed tabs go
//! on a stack so they can be reopened in place.
//!
//! The methods live in one file per job:
//!
//! - this file: spaces, opening and showing tabs.
//! - `arrange`: pinning, moving and duplicating tabs, and switching spaces.
//! - `closing`: closing, bulk closing, reopening and moving between windows.
//! - `closed_list`: the recently closed list, who closed each tab, and reopening one.
//! - `closed_records`: closed tabs as plain records, for the session file.
//! - `essentials`: each profile's grid of tiles.
//! - `folders`: named groups inside a space's Pinned section and tab list.
//! - `pinned`: the page a pinned tab was pinned on, and unloading.
//! - `profiles`: which profile each space and tab loads in.
//! - `recent`: most recently used order for Ctrl+Tab.
//! - `split`: two tabs side by side, see [`super::split`].
//! - `split_drop`: splitting with a tab dragged onto the page, and going back.
//! - `page`: what pages report back: URL, title, favicon, sound.

mod arrange;
mod below;
mod closed_list;
mod closed_records;
mod closing;
mod done;
mod essentials;
mod folders;
mod imported;
mod page;
mod pinned;
mod profiles;
mod recent;
mod replay;
mod split;
mod split_drop;
mod taken;
mod task;
mod usage;

use std::collections::HashMap;

use tandem_core::trail::Step;
use tandem_core::{Answer, Control, SpaceKey, TabId};

use super::trail::Entry;
use crate::UiMacError;

pub use self::closed_list::{ClosedBy, ClosedEntry};
pub use self::closed_records::ClosedRecord;
pub use self::closing::CloseOutcome;
pub use self::essentials::MAX_ESSENTIALS;
pub use self::imported::ImportedCounts;
pub use self::split_drop::Shown;
pub use self::usage::UsageCounts;
pub use super::folder::{Folder, FolderId, SectionEntry};
pub use super::space::{Section, Space, SpaceId};
pub use super::tab::{AgentTab, NavState, Tab, TabAudio};

/// All spaces and tabs in one window.
#[derive(Debug, Clone)]
pub struct Browser {
    tabs: HashMap<TabId, Tab>,
    spaces: Vec<Space>,
    active_space: usize,
    /// Each profile's Essentials. A space shows its profile's grid.
    essentials: essentials::Grids,
    closed: Vec<closing::ClosedBatch>,
    typed: Vec<String>,
    next_space: u64,
    next_folder: u64,
    cycle: Option<recent::Cycle>,
    /// Named profiles the spaces can use.
    profiles: super::profile::Profiles,
}

impl Default for Browser {
    fn default() -> Self {
        Self::new("Home")
    }
}

impl Browser {
    /// Creates a browser with one empty space. There is always at least one.
    #[must_use]
    pub fn new(first_space: impl Into<String>) -> Self {
        Self {
            tabs: HashMap::new(),
            spaces: vec![Space::new(SpaceId(0), first_space.into())],
            active_space: 0,
            essentials: essentials::Grids::default(),
            closed: Vec::new(),
            typed: Vec::new(),
            next_space: 1,
            next_folder: 1,
            cycle: None,
            profiles: super::profile::Profiles::default(),
        }
    }

    /// Adds a space at the end and returns its ID. Does not switch to it.
    pub fn add_space(&mut self, name: impl Into<String>) -> SpaceId {
        let id = SpaceId(self.next_space);
        self.next_space += 1;
        self.spaces.push(Space::new(id, name.into()));
        id
    }

    /// All spaces in order.
    #[must_use]
    pub fn spaces(&self) -> &[Space] {
        &self.spaces
    }

    /// Index of the active space in [`Browser::spaces`].
    #[must_use]
    pub fn active_space_index(&self) -> usize {
        self.active_space
    }

    /// The space shown in the sidebar.
    #[must_use]
    pub fn active_space(&self) -> &Space {
        &self.spaces[self.active_space]
    }

    /// A space by ID.
    #[must_use]
    pub fn space(&self, id: SpaceId) -> Option<&Space> {
        self.spaces.iter().find(|s| s.id == id)
    }

    /// Index in [`Browser::spaces`] of the space with this key, if this window has it.
    #[must_use]
    pub fn space_with_key(&self, key: SpaceKey) -> Option<usize> {
        self.spaces.iter().position(|s| s.key == key)
    }

    /// Gives a restored space the key it was saved with.
    pub(crate) fn restore_space_key(&mut self, space: SpaceId, key: SpaceKey) {
        if let Some(space) = self.spaces.iter_mut().find(|s| s.id == space) {
            space.key = key;
        }
    }

    /// Index of a space by ID.
    fn space_index(&self, id: SpaceId) -> Result<usize, UiMacError> {
        self.spaces
            .iter()
            .position(|s| s.id == id)
            .ok_or(UiMacError::UnknownSpace(id))
    }

    /// A tab by ID.
    #[must_use]
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.get(&id)
    }

    /// The name of the agent that owns a tab, if one does.
    #[must_use]
    pub fn agent_name(&self, id: TabId) -> Option<&str> {
        self.tabs.get(&id)?.agent.as_ref().map(|a| a.name.as_str())
    }

    fn tab_mut(&mut self, id: TabId) -> Result<&mut Tab, UiMacError> {
        self.tabs.get_mut(&id).ok_or(UiMacError::UnknownTab(id))
    }

    /// Every open tab, in no particular order.
    pub fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.values()
    }

    /// The tab shown in the content area.
    #[must_use]
    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_space().active.and_then(|id| self.tabs.get(&id))
    }

    /// Index of the space holding a tab. Essentials show in every space of
    /// their profile, so they answer the active one when it has that profile,
    /// else the first such space showing it, else the first such space.
    #[must_use]
    pub fn space_index_of(&self, tab: TabId) -> Option<usize> {
        if let Some((profile, _)) = self.essentials.find(tab) {
            if self.active_space().profile == profile {
                return Some(self.active_space);
            }
            let mine = |s: &&Space| s.profile == profile;
            return self
                .spaces
                .iter()
                .position(|s| mine(&s) && s.active == Some(tab))
                .or_else(|| self.spaces.iter().position(|s| mine(&s)));
        }
        self.spaces.iter().position(|s| s.position(tab).is_some())
    }

    /// Section and index of a tab: in its profile's Essentials, or in whichever
    /// space holds it.
    #[must_use]
    pub fn position(&self, tab: TabId) -> Option<(Section, usize)> {
        if let Some((_, i)) = self.essentials.find(tab) {
            return Some((Section::Essentials, i));
        }
        self.spaces.iter().find_map(|s| s.position(tab))
    }

    /// The list a section keeps its tabs in: the Essentials of the space's
    /// profile, or a section of the space at `space`.
    fn list_mut(&mut self, space: usize, section: Section) -> &mut Vec<TabId> {
        let Self {
            spaces, essentials, ..
        } = self;
        let profile = spaces[space].profile;
        match spaces[space].section_mut(section) {
            Some(list) => list,
            None => essentials.of_mut(profile),
        }
    }

    /// The tabs of the active space in sidebar order, Essentials first. Cmd+1..9
    /// and Cmd+Opt+Down and Up walk this.
    #[must_use]
    pub fn sidebar_order(&self) -> Vec<TabId> {
        self.essentials()
            .iter()
            .copied()
            .chain(self.active_space().ordered())
            .collect()
    }

    /// Every tab in the window: every profile's Essentials, then each space in
    /// sidebar order.
    pub fn every_tab_ordered(&self) -> impl Iterator<Item = TabId> + '_ {
        self.all_essentials()
            .chain(self.spaces.iter().flat_map(Space::ordered))
    }

    /// True when `tab` shows in the space at `index`: one of its tabs, or an
    /// Essential of its profile.
    fn shows_in(&self, index: usize, tab: TabId) -> bool {
        let space = &self.spaces[index];
        self.essentials.of(space.profile).contains(&tab) || space.position(tab).is_some()
    }

    /// Keeps a tab's pinned page in step with the section it just landed in.
    /// A tab entering a keeping section remembers its page, unless it already
    /// has one. A tab anywhere else forgets it.
    fn placed(&mut self, tab: TabId, section: Section) {
        if let Some(t) = self.tabs.get_mut(&tab) {
            if section.keeps_tabs() {
                if t.pinned_url.is_none() {
                    t.pinned_url = Some(t.url.clone());
                }
            } else {
                t.pinned_url = None;
            }
        }
    }

    /// Opens a tab at the end of the active space's tab group and activates it.
    pub fn open_tab(&mut self, url: impl Into<String>, title: impl Into<String>) -> TabId {
        let tab = Tab::new(url, title);
        let id = tab.id;
        self.list_mut(self.active_space, Section::Tabs).push(id);
        self.spaces[self.active_space].set_active(Some(id));
        self.tabs.insert(id, tab);
        tracing::debug!(%id, "tab opened");
        id
    }

    /// Adds a tab to a section of any space. Activates it only if asked. A tab
    /// for full Essentials lands in the space's tabs instead.
    pub fn add_tab(
        &mut self,
        space: SpaceId,
        section: Section,
        url: impl Into<String>,
        title: impl Into<String>,
        activate: bool,
    ) -> Result<TabId, UiMacError> {
        let index = self.space_index(space)?;
        let tab = Tab::new(url, title);
        let id = tab.id;
        let section = if section.is_window_wide() && self.grid_full(self.spaces[index].profile) {
            Section::Tabs
        } else {
            section
        };
        self.list_mut(index, section).push(id);
        let s = &mut self.spaces[index];
        if activate || s.active.is_none() {
            s.set_active(Some(id));
        }
        self.tabs.insert(id, tab);
        self.placed(id, section);
        Ok(id)
    }

    /// Shows a tab. Switches to its space if needed.
    pub fn activate(&mut self, tab: TabId) -> Result<(), UiMacError> {
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        self.active_space = index;
        self.spaces[index].set_active(Some(tab));
        Ok(())
    }

    /// Activates the tab at a 1-based position in [`Browser::sidebar_order`], as
    /// Cmd+1..9 do: Essentials first, then the space's tabs. 9 means the last tab.
    pub fn select_number(&mut self, number: u8) -> Option<TabId> {
        let ordered = self.sidebar_order();
        let id = match number {
            0 => return None,
            9 => *ordered.last()?,
            n => *ordered.get(usize::from(n) - 1)?,
        };
        self.spaces[self.active_space].set_active(Some(id));
        Some(id)
    }

    /// Activates the next or previous tab in sidebar order, wrapping around.
    pub fn cycle_tab(&mut self, forward: bool) -> Option<TabId> {
        let ordered = self.sidebar_order();
        if ordered.is_empty() {
            return None;
        }
        let current = self
            .active_space()
            .active
            .and_then(|a| ordered.iter().position(|t| *t == a));
        let n = ordered.len();
        let next = match (current, forward) {
            (None, _) => 0,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        let id = ordered[next];
        self.spaces[self.active_space].set_active(Some(id));
        Some(id)
    }

    /// Opens a tab for an agent at the end of the active space's agent group.
    /// The agent drives it. It is not shown unless the space has no active tab.
    pub fn open_agent_tab(
        &mut self,
        agent: impl Into<String>,
        url: impl Into<String>,
        title: impl Into<String>,
    ) -> TabId {
        self.open_agent_tab_as(TabId::new(), agent, url, title)
    }

    /// Like [`Browser::open_agent_tab`], under an ID the broker chose.
    pub fn open_agent_tab_as(
        &mut self,
        id: TabId,
        agent: impl Into<String>,
        url: impl Into<String>,
        title: impl Into<String>,
    ) -> TabId {
        let mut tab = Tab::new(url, title);
        tab.id = id;
        let mut agent = AgentTab::new(agent, false);
        agent.trail.push(Entry::Opened);
        tab.agent = Some(agent);
        let id = tab.id;
        // An agent's tabs sit together in the sidebar.
        let list = self.spaces[self.active_space].section(Section::Agents);
        let name = tab.agent.as_ref().map_or("", |a| a.name.as_str());
        let at = crate::model::agents::insert_index(list, name, |t| self.agent_name(t));
        self.list_mut(self.active_space, Section::Agents)
            .insert(at, id);
        let space = &mut self.spaces[self.active_space];
        if space.active.is_none() {
            space.set_active(Some(id));
        }
        self.tabs.insert(id, tab);
        tracing::debug!(%id, "agent tab opened");
        id
    }

    /// Sets who controls an agent's tab. Fails for tabs no agent owns.
    pub fn set_control(&mut self, tab: TabId, control: Control) -> Result<(), UiMacError> {
        let t = self.tab_mut(tab)?;
        let agent = t.agent.as_mut().ok_or(UiMacError::NotAgentTab(tab))?;
        // The human's answer already said what happened, so going back to the agent
        // after it adds nothing.
        let answered = matches!(agent.control, Control::AwaitingApproval { .. })
            && control == Control::Agent
            && matches!(agent.trail.last(), Some(Entry::Answered { .. }));
        if let Some(entry) = Entry::for_control(&agent.control, &control)
            && !answered
        {
            agent.trail.push(entry);
        }
        agent.control = control;
        Ok(())
    }

    /// The human answered the approval `tab` waits on. Adds the answer to its trail,
    /// which closes the ask, and returns true. False when the tab has no open ask
    /// or the ask does not offer `answer`.
    pub fn answer_approval(&mut self, tab: TabId, answer: Answer) -> bool {
        let Some(agent) = self.tab_mut(tab).ok().and_then(|t| t.agent.as_mut()) else {
            return false;
        };
        let Some(ask) = agent.open_ask().cloned() else {
            return false;
        };
        if !ask.answers().contains(&answer) {
            return false;
        }
        agent.trail.push(Entry::Answered { ask, answer });
        true
    }

    /// Adds a step to an agent tab's trail. Fails for tabs no agent owns.
    pub fn push_step(&mut self, tab: TabId, step: Step) -> Result<(), UiMacError> {
        let t = self.tab_mut(tab)?;
        let agent = t.agent.as_mut().ok_or(UiMacError::NotAgentTab(tab))?;
        agent.trail.push(Entry::Agent(step));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn browser_with(n: usize) -> (Browser, Vec<TabId>) {
        let mut b = Browser::default();
        let ids = (0..n)
            .map(|i| b.open_tab(format!("https://site{i}.test/"), format!("Site {i}")))
            .collect();
        (b, ids)
    }

    #[test]
    fn open_appends_and_activates() {
        let (b, ids) = browser_with(3);
        assert_eq!(b.active_space().tabs(), ids.as_slice());
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[2]));
    }

    #[test]
    fn close_activates_tab_below_then_above() {
        let (mut b, ids) = browser_with(3);
        b.activate(ids[1]).unwrap();
        b.close(ids[1]).unwrap();
        assert_eq!(b.active_space().active(), Some(ids[2]));
        b.close(ids[2]).unwrap();
        assert_eq!(b.active_space().active(), Some(ids[0]));
        b.close(ids[0]).unwrap();
        assert_eq!(b.active_space().active(), None);
    }

    #[test]
    fn close_inactive_keeps_active() {
        let (mut b, ids) = browser_with(3);
        b.close(ids[0]).unwrap();
        assert_eq!(b.active_space().active(), Some(ids[2]));
    }

    #[test]
    fn reopen_restores_position_and_id() {
        let (mut b, ids) = browser_with(3);
        assert_eq!(b.last_closed_ago(), None);
        b.close(ids[1]).unwrap();
        assert!(b.last_closed_ago().is_some_and(|ago| ago.as_secs() < 60));
        b.close(ids[0]).unwrap();
        assert_eq!(b.reopen_closed(), Some(ids[0]));
        assert_eq!(b.reopen_closed(), Some(ids[1]));
        assert_eq!(b.active_space().tabs(), ids.as_slice());
        assert_eq!(b.active_space().active(), Some(ids[1]));
        assert_eq!(b.reopen_closed(), None);
    }

    #[test]
    fn reopen_switches_back_to_the_tabs_space() {
        let (mut b, ids) = browser_with(1);
        b.add_space("Work");
        b.close(ids[0]).unwrap();
        b.switch_space(1);
        assert_eq!(b.reopen_closed(), Some(ids[0]));
        assert_eq!(b.active_space_index(), 0);
    }

    #[test]
    fn pin_and_unpin_move_between_sections() {
        let (mut b, ids) = browser_with(3);
        b.set_pinned(ids[1], true).unwrap();
        assert_eq!(b.active_space().pinned(), &[ids[1]]);
        assert_eq!(b.active_space().tabs(), &[ids[0], ids[2]]);
        b.set_pinned(ids[1], false).unwrap();
        assert_eq!(b.active_space().tabs(), &[ids[1], ids[0], ids[2]]);
        assert!(b.active_space().pinned().is_empty());
    }

    #[test]
    fn move_to_crosses_groups_and_expands_the_target() {
        let (mut b, ids) = browser_with(3);
        b.toggle_collapsed(Section::Pinned);
        assert!(b.active_space().is_collapsed(Section::Pinned));
        b.move_to(ids[2], Section::Pinned, 5).unwrap();
        assert!(!b.active_space().is_collapsed(Section::Pinned));
        b.move_to(ids[1], Section::Pinned, 0).unwrap();
        assert_eq!(b.active_space().pinned(), &[ids[1], ids[2]]);
        let ordered: Vec<_> = b.active_space().ordered().collect();
        assert_eq!(ordered, vec![ids[1], ids[2], ids[0]]);
    }

    #[test]
    fn agent_tabs_stay_in_the_agent_group() {
        let (mut b, ids) = browser_with(1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        assert_eq!(b.active_space().section(Section::Agents), &[agent]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[0]), "not shown");
        b.move_to(agent, Section::Tabs, 0).unwrap();
        b.set_pinned(agent, true).unwrap();
        b.move_to(ids[0], Section::Agents, 0).unwrap();
        assert_eq!(b.active_space().section(Section::Agents), &[agent]);
        assert_eq!(b.active_space().tabs(), &[ids[0]]);
    }

    #[test]
    fn an_agent_tab_takes_the_brokers_id() {
        let (mut b, _) = browser_with(1);
        let id = TabId::new();
        assert_eq!(b.open_agent_tab_as(id, "claude", "about:blank", ""), id);
        assert_eq!(b.active_space().section(Section::Agents), &[id]);
        let tab = b.tab(id).unwrap();
        assert_eq!(tab.agent.as_ref().map(|a| a.name.as_str()), Some("claude"));
    }

    #[test]
    fn control_changes_only_for_agent_tabs() {
        let (mut b, ids) = browser_with(1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.set_control(agent, Control::Human).unwrap();
        assert_eq!(
            b.tab(agent)
                .and_then(|t| t.agent.as_ref())
                .map(|a| &a.control),
            Some(&Control::Human)
        );
        assert_eq!(
            b.set_control(ids[0], Control::Agent),
            Err(UiMacError::NotAgentTab(ids[0]))
        );
    }

    #[test]
    fn select_number_counts_pinned_first_and_nine_is_last() {
        let (mut b, ids) = browser_with(4);
        b.set_pinned(ids[3], true).unwrap();
        assert_eq!(b.select_number(1), Some(ids[3]));
        assert_eq!(b.select_number(2), Some(ids[0]));
        assert_eq!(b.select_number(9), Some(ids[2]));
        assert_eq!(b.select_number(7), None);
        assert_eq!(b.select_number(0), None);
    }

    #[test]
    fn cycle_tab_wraps() {
        let (mut b, ids) = browser_with(3);
        assert_eq!(b.cycle_tab(true), Some(ids[0]));
        assert_eq!(b.cycle_tab(false), Some(ids[2]));
        assert_eq!(b.cycle_tab(false), Some(ids[1]));
    }

    #[test]
    fn spaces_switch_without_wrapping() {
        let mut b = Browser::default();
        b.add_space("Work");
        assert!(!b.cycle_space(false));
        assert!(b.cycle_space(true));
        assert_eq!(b.active_space().name(), "Work");
        assert!(!b.cycle_space(true));
        assert!(!b.switch_space(5));
        assert!(b.switch_space(0));
    }

    #[test]
    fn activate_switches_space() {
        let mut b = Browser::default();
        let work = b.add_space("Work");
        let t = b
            .add_tab(work, Section::Tabs, "https://a.test", "A", false)
            .unwrap();
        b.activate(t).unwrap();
        assert_eq!(b.active_space().id(), work);
        assert_eq!(b.active_tab().map(|t| t.id), Some(t));
    }

    #[test]
    fn navigate_records_typed_urls_most_recent_first() {
        let (mut b, ids) = browser_with(1);
        b.navigate(ids[0], "https://a.test/").unwrap();
        b.navigate(ids[0], "https://b.test/").unwrap();
        b.navigate(ids[0], "https://a.test/").unwrap();
        assert_eq!(b.typed_urls(), &["https://a.test/", "https://b.test/"]);
        assert_eq!(b.tab(ids[0]).unwrap().display_title(), "a.test");
    }

    #[test]
    fn unknown_tab_is_an_error() {
        let mut b = Browser::default();
        let ghost = TabId::new();
        assert_eq!(b.close(ghost), Err(UiMacError::UnknownTab(ghost)));
        assert_eq!(b.activate(ghost), Err(UiMacError::UnknownTab(ghost)));
    }

    #[test]
    fn audio_shows_while_playing_or_muted() {
        let mut b = Browser::new("Personal");
        let tab = b.open_tab("https://a.example/", "A");
        let audio = |b: &Browser| b.tab(tab).map(|t| t.audio).unwrap_or_default();
        assert!(!audio(&b).shown());
        b.set_audio_playing(tab, true).ok();
        assert!(audio(&b).shown());
        assert_eq!(b.toggle_muted(tab), Ok(true));
        b.set_audio_playing(tab, false).ok();
        assert!(audio(&b).shown(), "a muted tab keeps its speaker");
        assert_eq!(b.toggle_muted(tab), Ok(false));
        assert!(!audio(&b).shown());
        let ghost = TabId::new();
        assert_eq!(b.toggle_muted(ghost), Err(UiMacError::UnknownTab(ghost)));
    }

    #[test]
    fn badge_uses_host_without_www() {
        let t = Tab::new("https://www.github.com/x", "");
        assert_eq!(t.badge(), 'G');
        assert_eq!(t.display_title(), "github.com");
    }

    #[test]
    fn set_url_keeps_title_and_typed_history() {
        let mut b = Browser::new("Personal");
        let tab = b.open_tab("https://a.example/", "A");
        b.set_url(tab, "https://a.example/next").ok();
        let t = b.tab(tab).cloned();
        assert_eq!(
            t.as_ref().map(|t| t.url.as_str()),
            Some("https://a.example/next")
        );
        assert_eq!(t.as_ref().map(|t| t.title.as_str()), Some("A"));
        assert!(b.typed_urls().is_empty());
    }

    #[test]
    fn favicon_survives_same_site_moves_only() {
        let mut b = Browser::new("Personal");
        let tab = b.open_tab("https://a.example/", "A");
        let icon: Arc<[u8]> = Arc::from(&[1u8, 2, 3][..]);
        b.set_favicon(tab, Some(icon.clone())).ok();
        b.set_url(tab, "https://a.example/next").ok();
        assert_eq!(b.tab(tab).and_then(|t| t.favicon.clone()), Some(icon));
        b.set_url(tab, "https://b.example/").ok();
        assert_eq!(b.tab(tab).and_then(|t| t.favicon.clone()), None);
    }

    #[test]
    fn detach_and_attach_move_a_tab_between_windows() {
        let (mut from, ids) = browser_with(3);
        let _ = from.activate(ids[1]);
        let agent = from.open_agent_tab("claude", "https://a.test/", "");
        let mut to = Browser::new("Work");

        let tab = from.detach(ids[1]).unwrap();
        assert_eq!(from.active_tab().map(|t| t.id), Some(ids[2]));
        assert!(from.tab(ids[1]).is_none());
        assert_eq!(from.closed_count(), 0);
        assert!(from.detach(ids[1]).is_err());

        assert_eq!(to.attach(tab), ids[1]);
        assert_eq!(to.active_tab().map(|t| t.id), Some(ids[1]));
        assert_eq!(to.active_space().section(Section::Tabs), &[ids[1]]);

        let moved = from.detach(agent).unwrap();
        to.attach(moved);
        assert_eq!(to.active_space().section(Section::Agents), &[agent]);
    }
}
