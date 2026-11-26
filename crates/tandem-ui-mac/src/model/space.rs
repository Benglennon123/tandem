//! Spaces and the sections they sort tabs into.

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
    pub(super) groups: [Vec<TabId>; 3],
    pub(super) collapsed: [bool; 3],
    pub(super) active: Option<TabId>,
}

impl Space {
    pub(super) fn new(id: SpaceId, name: String) -> Self {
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
