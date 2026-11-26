//! Spaces and the sections they sort tabs into.
//!
//! Section rules live on [`Section`], not in the code that moves tabs, so a new
//! section, such as an Essentials grid, only has to answer the same questions:
//! does it hold agent tabs, does it keep its tabs when they close, can it be cleared.

use tandem_core::TabId;

/// Identifier of a space. Local to the chrome, unlike [`TabId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SpaceId(pub(super) u64);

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

/// Number of sections. Sizes the per-section arrays in [`Space`].
pub(super) const SECTIONS: usize = 3;

impl Section {
    /// Every section, in sidebar order.
    pub const ALL: [Self; SECTIONS] = [Self::Pinned, Self::Tabs, Self::Agents];

    /// True for the one section agent tabs live in. Agent tabs never leave it,
    /// and the human's tabs never enter it.
    #[must_use]
    pub fn holds_agents(self) -> bool {
        self == Self::Agents
    }

    /// True when a tab in this section may land here, given whether an agent owns it.
    #[must_use]
    pub fn accepts(self, agent: bool) -> bool {
        self.holds_agents() == agent
    }

    /// True when closing a tab here unloads it instead of removing it. These tabs
    /// are the bookmarks, see ADR 0009, and remember the page they were pinned on.
    #[must_use]
    pub fn keeps_tabs(self) -> bool {
        self == Self::Pinned
    }

    /// True when the section's header offers "Clear", closing every tab in it.
    #[must_use]
    pub fn clearable(self) -> bool {
        self == Self::Tabs
    }

    /// Name shown in the group header.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Pinned => "Pinned",
            Self::Tabs => "Tabs",
            Self::Agents => "Agents",
        }
    }

    pub(super) fn index(self) -> usize {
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
    pub(super) id: SpaceId,
    pub(super) name: String,
    pub(super) groups: [Vec<TabId>; SECTIONS],
    pub(super) collapsed: [bool; SECTIONS],
    pub(super) active: Option<TabId>,
    /// Tabs most recently shown first, for Ctrl+Tab.
    pub(super) recent: Vec<TabId>,
}

impl Space {
    pub(super) fn new(id: SpaceId, name: String) -> Self {
        Self {
            id,
            name,
            groups: Default::default(),
            collapsed: [false; SECTIONS],
            active: None,
            recent: Vec::new(),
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

    pub(super) fn section_mut(&mut self, section: Section) -> &mut Vec<TabId> {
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

    /// Tabs most recently shown first. Tabs never shown are missing.
    #[must_use]
    pub fn recent(&self) -> &[TabId] {
        &self.recent
    }

    /// Shows a tab and makes it the most recently used. `None` shows nothing.
    pub(super) fn set_active(&mut self, tab: Option<TabId>) {
        self.active = tab;
        if let Some(tab) = tab {
            self.recent.retain(|t| *t != tab);
            self.recent.insert(0, tab);
        }
    }

    /// Drops a tab from the recent list, when it leaves the space.
    pub(super) fn forget(&mut self, tab: TabId) {
        self.recent.retain(|t| *t != tab);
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

    pub(super) fn remove(&mut self, tab: TabId) -> Option<(Section, usize)> {
        let (section, index) = self.position(tab)?;
        self.section_mut(section).remove(index);
        Some((section, index))
    }
}
