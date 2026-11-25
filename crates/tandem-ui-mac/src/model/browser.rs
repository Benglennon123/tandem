//! Spaces and tabs as the human sees them in the sidebar.
//!
//! A [`Browser`] holds spaces. Each [`Space`] sorts its tabs into groups, the
//! [`Section`]s: pinned, tabs and agents, each in its own order and each
//! collapsible. A space has one active tab. Closed tabs go on a stack so they
//! can be reopened in place.

use std::{collections::HashMap, sync::Arc};

use tandem_core::{Control, TabId};

use crate::UiMacError;

/// Most closed tabs kept for reopening.
const CLOSED_LIMIT: usize = 64;

/// Most typed URLs kept for command bar suggestions.
const TYPED_LIMIT: usize = 256;

/// Identifier of a space. Local to the chrome, unlike [`TabId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SpaceId(u64);

/// Loading and history state, as the page reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NavState {
    /// The page is loading.
    pub loading: bool,
    /// History has a page to go back to.
    pub can_go_back: bool,
    /// History has a page to go forward to.
    pub can_go_forward: bool,
}

/// The agent that owns a tab, and who drives it right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTab {
    /// The agent's display name.
    pub name: String,
    /// Who controls the tab, as the broker reports it.
    pub control: Control,
}

/// One tab as the chrome knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// Same ID the broker uses, so chrome and broker agree on tabs.
    pub id: TabId,
    /// Current URL.
    pub url: String,
    /// Page title. Empty until the page reports one.
    pub title: String,
    /// Loading and history state.
    pub nav: NavState,
    /// The owning agent, for tabs an agent opened.
    pub agent: Option<AgentTab>,
    /// The site's icon as PNG bytes, once the page reports one.
    pub favicon: Option<Arc<[u8]>>,
}

impl Tab {
    /// Creates a tab with a fresh ID.
    #[must_use]
    pub fn new(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: TabId::new(),
            url: url.into(),
            title: title.into(),
            nav: NavState::default(),
            agent: None,
            favicon: None,
        }
    }

    /// True when the tab has no real page yet: no URL or `about:blank`.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.url.is_empty() || self.url == "about:blank"
    }

    /// True for an `https` page.
    #[must_use]
    pub fn is_secure(&self) -> bool {
        self.url.starts_with("https://")
    }

    /// Short address for the sidebar's address bar: the host, or nothing for a blank tab.
    #[must_use]
    pub fn address_label(&self) -> String {
        if self.is_blank() {
            String::new()
        } else {
            self.host()
        }
    }

    /// Host of the URL, or the whole URL when it has no host.
    #[must_use]
    pub fn host(&self) -> String {
        url::Url::parse(&self.url)
            .ok()
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_owned())
            })
            .unwrap_or_else(|| self.url.clone())
    }

    /// Title to show. Falls back to the host while the page has no title.
    #[must_use]
    pub fn display_title(&self) -> String {
        if self.title.trim().is_empty() {
            self.host()
        } else {
            self.title.clone()
        }
    }

    /// One letter used as a stand-in favicon.
    #[must_use]
    pub fn badge(&self) -> char {
        self.host()
            .chars()
            .chain(self.title.chars())
            .find(|c| c.is_alphanumeric())
            .map_or('•', |c| c.to_uppercase().next().unwrap_or(c))
    }
}

/// Host of a URL, if it has one. Used to tell when a tab moves to another site.
fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
}

/// The groups a space sorts its tabs into, top to bottom in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    /// Tabs kept within reach: mail, calendar, docs.
    Pinned,
    /// The human's tabs. New tabs land here.
    Tabs,
    /// Tabs agents opened and work in.
    Agents,
}

impl Section {
    /// Every section, in sidebar order.
    pub const ALL: [Self; 3] = [Self::Pinned, Self::Tabs, Self::Agents];

    /// Name shown in the group header.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Pinned => "Pinned",
            Self::Tabs => "Tabs",
            Self::Agents => "Agents",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Pinned => 0,
            Self::Tabs => 1,
            Self::Agents => 2,
        }
    }
}

/// A named set of tabs. The sidebar shows one space at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Space {
    id: SpaceId,
    name: String,
    groups: [Vec<TabId>; 3],
    collapsed: [bool; 3],
    active: Option<TabId>,
}

impl Space {
    fn new(id: SpaceId, name: String) -> Self {
        Self {
            id,
            name,
            groups: Default::default(),
            collapsed: [false; 3],
            active: None,
        }
    }

    /// This space's ID.
    #[must_use]
    pub fn id(&self) -> SpaceId {
        self.id
    }

    /// Display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Pinned tabs in order.
    #[must_use]
    pub fn pinned(&self) -> &[TabId] {
        self.section(Section::Pinned)
    }

    /// The human's tabs in order.
    #[must_use]
    pub fn tabs(&self) -> &[TabId] {
        self.section(Section::Tabs)
    }

    /// The tabs of one section in order.
    #[must_use]
    pub fn section(&self, section: Section) -> &[TabId] {
        &self.groups[section.index()]
    }

    fn section_mut(&mut self, section: Section) -> &mut Vec<TabId> {
        &mut self.groups[section.index()]
    }

    /// True when a section is folded away in the sidebar.
    #[must_use]
    pub fn is_collapsed(&self, section: Section) -> bool {
        self.collapsed[section.index()]
    }

    /// The tab shown in the content area while this space is active.
    #[must_use]
    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    /// All tabs in sidebar order: pinned, tabs, then agents.
    pub fn ordered(&self) -> impl Iterator<Item = TabId> + '_ {
        self.groups.iter().flatten().copied()
    }

    /// Number of tabs in every section.
    #[must_use]
    pub fn len(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
    }

    /// True when the space has no tabs.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Section and index of a tab, if it lives in this space.
    #[must_use]
    pub fn position(&self, tab: TabId) -> Option<(Section, usize)> {
        Section::ALL.into_iter().find_map(|section| {
            self.section(section)
                .iter()
                .position(|t| *t == tab)
                .map(|i| (section, i))
        })
    }

    fn remove(&mut self, tab: TabId) -> Option<(Section, usize)> {
        let (section, index) = self.position(tab)?;
        self.section_mut(section).remove(index);
        Some((section, index))
    }
}

/// A closed tab and where it was, for reopening.
#[derive(Debug, Clone)]
struct ClosedTab {
    tab: Tab,
    space: SpaceId,
    section: Section,
    index: usize,
}

/// All spaces and tabs in one window.
#[derive(Debug, Clone)]
pub struct Browser {
    tabs: HashMap<TabId, Tab>,
    spaces: Vec<Space>,
    active_space: usize,
    closed: Vec<ClosedTab>,
    typed: Vec<String>,
    next_space: u64,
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
            closed: Vec::new(),
            typed: Vec::new(),
            next_space: 1,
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

    /// A tab by ID.
    #[must_use]
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.get(&id)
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

    /// Index of the space holding a tab.
    #[must_use]
    pub fn space_index_of(&self, tab: TabId) -> Option<usize> {
        self.spaces.iter().position(|s| s.position(tab).is_some())
    }

    /// Opens a tab at the end of the active space's tab group and activates it.
    pub fn open_tab(&mut self, url: impl Into<String>, title: impl Into<String>) -> TabId {
        let tab = Tab::new(url, title);
        let id = tab.id;
        let space = &mut self.spaces[self.active_space];
        space.section_mut(Section::Tabs).push(id);
        space.active = Some(id);
        self.tabs.insert(id, tab);
        tracing::debug!(%id, "tab opened");
        id
    }

    /// Adds a tab to a section of any space. Activates it only if asked.
    pub fn add_tab(
        &mut self,
        space: SpaceId,
        section: Section,
        url: impl Into<String>,
        title: impl Into<String>,
        activate: bool,
    ) -> Result<TabId, UiMacError> {
        let index = self
            .spaces
            .iter()
            .position(|s| s.id == space)
            .ok_or(UiMacError::UnknownSpace(space))?;
        let tab = Tab::new(url, title);
        let id = tab.id;
        let s = &mut self.spaces[index];
        s.section_mut(section).push(id);
        if activate || s.active.is_none() {
            s.active = Some(id);
        }
        self.tabs.insert(id, tab);
        Ok(id)
    }

    /// Shows a tab. Switches to its space if needed.
    pub fn activate(&mut self, tab: TabId) -> Result<(), UiMacError> {
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        self.active_space = index;
        self.spaces[index].active = Some(tab);
        Ok(())
    }

    /// Activates the tab at a 1-based position, as Cmd+1..9 do. 9 means the last tab.
    pub fn select_number(&mut self, number: u8) -> Option<TabId> {
        let ordered: Vec<TabId> = self.active_space().ordered().collect();
        let id = match number {
            0 => return None,
            9 => *ordered.last()?,
            n => *ordered.get(usize::from(n) - 1)?,
        };
        self.spaces[self.active_space].active = Some(id);
        Some(id)
    }

    /// Activates the next or previous tab in sidebar order, wrapping around.
    pub fn cycle_tab(&mut self, forward: bool) -> Option<TabId> {
        let ordered: Vec<TabId> = self.active_space().ordered().collect();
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
        self.spaces[self.active_space].active = Some(id);
        Some(id)
    }

    /// Closes a tab. The tab below it becomes active, or the one above if it was last.
    pub fn close(&mut self, tab: TabId) -> Result<(), UiMacError> {
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let space = &mut self.spaces[index];
        let pos = space
            .ordered()
            .position(|t| t == tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let (section, slot) = space.remove(tab).ok_or(UiMacError::UnknownTab(tab))?;
        if space.active == Some(tab) {
            let remaining: Vec<TabId> = space.ordered().collect();
            space.active = remaining.get(pos).or(remaining.last()).copied();
        }
        let space_id = space.id;
        let data = self.tabs.remove(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        self.closed.push(ClosedTab {
            tab: data,
            space: space_id,
            section,
            index: slot,
        });
        if self.closed.len() > CLOSED_LIMIT {
            self.closed.remove(0);
        }
        tracing::debug!(%tab, "tab closed");
        Ok(())
    }

    /// Number of closed tabs that can be reopened.
    #[must_use]
    pub fn closed_count(&self) -> usize {
        self.closed.len()
    }

    /// Reopens the most recently closed tab where it was and activates it.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let closed = self.closed.pop()?;
        let index = self
            .spaces
            .iter()
            .position(|s| s.id == closed.space)
            .unwrap_or(self.active_space);
        let id = closed.tab.id;
        let list = self.spaces[index].section_mut(closed.section);
        let at = closed.index.min(list.len());
        list.insert(at, id);
        self.spaces[index].active = Some(id);
        self.active_space = index;
        self.tabs.insert(id, closed.tab);
        Some(id)
    }

    /// Pins or unpins a tab. Pinned tabs join the end of the pinned group.
    /// Unpinned tabs go to the top of the working group.
    pub fn set_pinned(&mut self, tab: TabId, pinned: bool) -> Result<(), UiMacError> {
        self.toggle_section(tab, Section::Pinned, pinned)
    }

    /// Opens a tab for an agent at the end of the active space's agent group.
    /// The agent drives it. It is not shown unless the space has no active tab.
    pub fn open_agent_tab(
        &mut self,
        agent: impl Into<String>,
        url: impl Into<String>,
        title: impl Into<String>,
    ) -> TabId {
        let mut tab = Tab::new(url, title);
        tab.agent = Some(AgentTab {
            name: agent.into(),
            control: Control::Agent,
        });
        let id = tab.id;
        let space = &mut self.spaces[self.active_space];
        space.section_mut(Section::Agents).push(id);
        space.active.get_or_insert(id);
        self.tabs.insert(id, tab);
        tracing::debug!(%id, "agent tab opened");
        id
    }

    /// Sets who controls an agent's tab. Fails for tabs no agent owns.
    pub fn set_control(&mut self, tab: TabId, control: Control) -> Result<(), UiMacError> {
        let t = self.tabs.get_mut(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        let agent = t.agent.as_mut().ok_or(UiMacError::NotAgentTab(tab))?;
        agent.control = control;
        Ok(())
    }

    /// Moves a tab into `section` when `into`, or out of it to the top of the
    /// tab group otherwise. A tab already where it should be stays put.
    /// Agent tabs stay in the agent group.
    fn toggle_section(
        &mut self,
        tab: TabId,
        section: Section,
        into: bool,
    ) -> Result<(), UiMacError> {
        let (current, _) = self
            .space_index_of(tab)
            .and_then(|i| self.spaces[i].position(tab))
            .ok_or(UiMacError::UnknownTab(tab))?;
        if current == Section::Agents {
            return Ok(());
        }
        match (into, current == section) {
            (true, false) => self.move_to(tab, section, usize::MAX),
            (false, true) => self.move_to(tab, Section::Tabs, 0),
            _ => Ok(()),
        }
    }

    /// Moves a tab to a section of its space, at an index clamped to that section.
    /// Expands the section so the tab stays in view. Agent tabs live only in the
    /// agent group and human tabs never do; other moves are ignored.
    pub fn move_to(
        &mut self,
        tab: TabId,
        section: Section,
        index: usize,
    ) -> Result<(), UiMacError> {
        let is_agent = self
            .tabs
            .get(&tab)
            .ok_or(UiMacError::UnknownTab(tab))?
            .agent
            .is_some();
        if is_agent != (section == Section::Agents) {
            return Ok(());
        }
        let space_index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let space = &mut self.spaces[space_index];
        space.remove(tab);
        let list = space.section_mut(section);
        let at = index.min(list.len());
        list.insert(at, tab);
        space.collapsed[section.index()] = false;
        Ok(())
    }

    /// Folds or unfolds a section of the active space.
    pub fn toggle_collapsed(&mut self, section: Section) {
        let space = &mut self.spaces[self.active_space];
        let c = &mut space.collapsed[section.index()];
        *c = !*c;
    }

    /// Moves a tab within its section. The index is clamped to the section.
    pub fn move_tab(&mut self, tab: TabId, to: usize) -> Result<(), UiMacError> {
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let space = &mut self.spaces[index];
        let (section, from) = space.position(tab).ok_or(UiMacError::UnknownTab(tab))?;
        let list = space.section_mut(section);
        let item = list.remove(from);
        let to = to.min(list.len());
        list.insert(to, item);
        Ok(())
    }

    /// Switches to the space at `index`. Returns false if it does not exist or is already active.
    pub fn switch_space(&mut self, index: usize) -> bool {
        if index >= self.spaces.len() || index == self.active_space {
            return false;
        }
        self.active_space = index;
        true
    }

    /// Switches to the next or previous space without wrapping.
    pub fn cycle_space(&mut self, forward: bool) -> bool {
        let next = if forward {
            self.active_space + 1
        } else if self.active_space == 0 {
            return false;
        } else {
            self.active_space - 1
        };
        self.switch_space(next)
    }

    /// Points a tab at a new URL and remembers it as typed.
    pub fn navigate(&mut self, tab: TabId, url: impl Into<String>) -> Result<(), UiMacError> {
        let url = url.into();
        let t = self.tabs.get_mut(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        if host_of(&t.url) != host_of(&url) {
            t.favicon = None;
        }
        t.url.clone_from(&url);
        t.title.clear();
        self.record_typed(url);
        Ok(())
    }

    /// Sets a tab's URL as the page reports it, after a link or redirect.
    /// Keeps the title and does not count as typed. Drops the favicon when the
    /// site changes, so another site's icon never shows.
    pub fn set_url(&mut self, tab: TabId, url: impl Into<String>) -> Result<(), UiMacError> {
        let t = self.tabs.get_mut(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        let url = url.into();
        if host_of(&t.url) != host_of(&url) {
            t.favicon = None;
        }
        t.url = url;
        Ok(())
    }

    /// Sets a tab's favicon as PNG bytes, or clears it with `None`.
    pub fn set_favicon(&mut self, tab: TabId, png: Option<Arc<[u8]>>) -> Result<(), UiMacError> {
        let t = self.tabs.get_mut(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        t.favicon = png;
        Ok(())
    }

    /// Sets a tab's title, as reported by the page.
    pub fn set_title(&mut self, tab: TabId, title: impl Into<String>) -> Result<(), UiMacError> {
        let t = self.tabs.get_mut(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        t.title = title.into();
        Ok(())
    }

    /// Sets a tab's loading and history state, as the page reports it.
    pub fn set_nav(&mut self, tab: TabId, nav: NavState) -> Result<(), UiMacError> {
        let t = self.tabs.get_mut(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        t.nav = nav;
        Ok(())
    }

    /// Remembers a typed URL, most recent first, without duplicates.
    pub fn record_typed(&mut self, url: impl Into<String>) {
        let url = url.into();
        self.typed.retain(|u| *u != url);
        self.typed.insert(0, url);
        self.typed.truncate(TYPED_LIMIT);
    }

    /// Typed URLs, most recent first.
    #[must_use]
    pub fn typed_urls(&self) -> &[String] {
        &self.typed
    }
}

#[cfg(test)]
mod tests {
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
        b.close(ids[1]).unwrap();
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
    fn move_tab_reorders_within_section_and_clamps() {
        let (mut b, ids) = browser_with(3);
        b.move_tab(ids[0], 2).unwrap();
        assert_eq!(b.active_space().tabs(), &[ids[1], ids[2], ids[0]]);
        b.move_tab(ids[0], 0).unwrap();
        assert_eq!(b.active_space().tabs(), ids.as_slice());
        b.move_tab(ids[0], 99).unwrap();
        assert_eq!(b.active_space().tabs(), &[ids[1], ids[2], ids[0]]);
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
}
