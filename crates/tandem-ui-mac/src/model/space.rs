//! Spaces and the sections they sort tabs into.
//!
//! Section rules live on [`Section`], not in the code that moves tabs, so a new
//! section only has to answer the same questions: does it hold agent tabs, does
//! it keep its tabs when they close, can it be cleared.
//!
//! Essentials are a section too, but they belong to the window, not a space:
//! the same tiles show in every space. A [`Space`] holds the other three, and
//! the folders inside its Pinned section and tab list, see [`super::folder`].

use tandem_core::{SessionId, SpaceKey, TabId};

use super::folder::{Folder, FolderId, SectionEntry, tidy};
use super::split::SplitPair;

/// Identifier of a space. Local to its window and this launch. What must last, such
/// as a link rule, uses its [`SpaceKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SpaceId(pub(super) u64);

/// The groups a space sorts its tabs into, top to bottom in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// The grid of tiles above every space. Same in every space of one profile.
    Essentials,
    /// Tabs kept within reach: mail, calendar, docs.
    Pinned,
    /// The human's tabs. New tabs land here.
    Tabs,
    /// Tabs agents opened and work in.
    Agents,
}

/// Number of sections a space holds. Sizes the per-section arrays in [`Space`].
pub(super) const SECTIONS: usize = 3;

impl Section {
    /// Every section a space holds, in sidebar order. Essentials sit above them
    /// and belong to the window.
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
    /// are the bookmarks, and remember the page they were pinned on.
    #[must_use]
    pub fn keeps_tabs(self) -> bool {
        matches!(self, Self::Essentials | Self::Pinned)
    }

    /// True for the window's section, shared by every space.
    #[must_use]
    pub fn is_window_wide(self) -> bool {
        self == Self::Essentials
    }

    /// True when the section can hold folders. Agent tabs never join one, and
    /// Essentials are a grid, not a list.
    #[must_use]
    pub fn holds_folders(self) -> bool {
        matches!(self, Self::Pinned | Self::Tabs)
    }

    /// True when the section's header offers "Clear", closing every loose tab in it.
    #[must_use]
    pub fn clearable(self) -> bool {
        self == Self::Tabs
    }

    /// Slot in a space's per-section arrays. `None` for Essentials, which the
    /// window holds.
    pub(super) fn slot(self) -> Option<usize> {
        match self {
            Self::Essentials => None,
            Self::Pinned => Some(0),
            Self::Tabs => Some(1),
            Self::Agents => Some(2),
        }
    }
}

/// A named set of tabs. The sidebar shows one space at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Space {
    pub(super) id: SpaceId,
    /// Names the space for good. Saved with the session.
    pub(super) key: SpaceKey,
    pub(super) name: String,
    pub(super) groups: [Vec<TabId>; SECTIONS],
    pub(super) collapsed: [bool; SECTIONS],
    pub(super) active: Option<TabId>,
    /// Tabs most recently shown first, for Ctrl+Tab. May hold Essentials shown here.
    pub(super) recent: Vec<TabId>,
    /// Folders in the Pinned section, then in the tab list. Each folder's tabs
    /// sit together in its section's list.
    pub(super) folders: Vec<Folder>,
    /// The named profile this space's tabs load in. `None` is Default. See
    /// [`super::profile`].
    pub(super) profile: Option<SessionId>,
    /// Side-by-side tab pairs in this space.
    pub(super) splits: Vec<SplitPair>,
}

impl Space {
    pub(super) fn new(id: SpaceId, name: String) -> Self {
        Self {
            id,
            key: SpaceKey::new(),
            name,
            groups: Default::default(),
            collapsed: [false; SECTIONS],
            active: None,
            recent: Vec::new(),
            folders: Vec::new(),
            profile: None,
            splits: Vec::new(),
        }
    }

    /// The named profile this space's tabs load in, or `None` for Default.
    #[must_use]
    pub fn profile(&self) -> Option<SessionId> {
        self.profile
    }

    /// This space's ID.
    #[must_use]
    pub fn id(&self) -> SpaceId {
        self.id
    }

    /// The space's key, the same after a rename and across launches.
    #[must_use]
    pub fn key(&self) -> SpaceKey {
        self.key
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

    /// The tabs of one section in order. Empty for Essentials, which the window holds.
    #[must_use]
    pub fn section(&self, section: Section) -> &[TabId] {
        section.slot().map_or(&[], |i| &self.groups[i])
    }

    /// The list of a section this space holds. `None` for Essentials.
    pub(super) fn section_mut(&mut self, section: Section) -> Option<&mut Vec<TabId>> {
        section.slot().map(|i| &mut self.groups[i])
    }

    /// True when a section is folded away in the sidebar.
    #[must_use]
    pub fn is_collapsed(&self, section: Section) -> bool {
        section.slot().is_some_and(|i| self.collapsed[i])
    }

    /// Folds or unfolds a section. Essentials never fold.
    pub(super) fn set_collapsed(&mut self, section: Section, collapsed: bool) {
        if let Some(i) = section.slot() {
            self.collapsed[i] = collapsed;
        }
    }

    /// Every folder of the space in sidebar order: Pinned first, then the tab list.
    #[must_use]
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// A folder by ID.
    #[must_use]
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub(super) fn folder_mut(&mut self, id: FolderId) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|f| f.id == id)
    }

    /// The folder a tab sits in, if any.
    #[must_use]
    pub fn folder_of(&self, tab: TabId) -> Option<FolderId> {
        self.folders
            .iter()
            .find(|f| f.tabs.contains(&tab))
            .map(|f| f.id)
    }

    /// A section as the sidebar lists it: loose tabs and folders, in order.
    #[must_use]
    pub fn entries(&self, section: Section) -> Vec<SectionEntry> {
        let mut out = Vec::new();
        for tab in self.section(section) {
            match self.folder_of(*tab) {
                None => out.push(SectionEntry::Tab(*tab)),
                Some(f) if !out.contains(&SectionEntry::Folder(f)) => {
                    out.push(SectionEntry::Folder(f));
                }
                Some(_) => {}
            }
        }
        out
    }

    /// Restores the folder rules after a list changed: members are tabs of
    /// their folder's section, folders are never empty, and each folder's tabs
    /// sit together where its first tab is.
    pub(super) fn tidy_folders(&mut self) {
        let mut all = std::mem::take(&mut self.folders);
        for section in Section::ALL.into_iter().filter(|s| s.holds_folders()) {
            let (mut mine, rest): (Vec<Folder>, Vec<Folder>) =
                all.into_iter().partition(|f| f.section == section);
            all = rest;
            if let Some(i) = section.slot() {
                tidy(&mut self.groups[i], &mut mine);
            }
            self.folders.extend(mine);
        }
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

    /// All tabs in sidebar order: pinned, tabs, then agents, with the two tabs
    /// of a split together. An Essential in a split is not one of them.
    pub fn ordered(&self) -> impl Iterator<Item = TabId> + '_ {
        self.groups
            .iter()
            .flatten()
            .flat_map(|t| self.rows_at(*t))
            .flatten()
            .filter(|t| self.splits.is_empty() || self.position(*t).is_some())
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

    /// Takes a tab out of its section, and out of its folder. Folders left
    /// empty go away. Any split holding the tab un-splits.
    pub(super) fn remove(&mut self, tab: TabId) -> Option<(Section, usize)> {
        let (section, index) = self.position(tab)?;
        self.section_mut(section)?.remove(index);
        if section.holds_folders() {
            for folder in &mut self.folders {
                folder.tabs.retain(|t| *t != tab);
            }
            self.tidy_folders();
        }
        self.splits.retain(|s| !s.contains(tab));
        Some((section, index))
    }
}
