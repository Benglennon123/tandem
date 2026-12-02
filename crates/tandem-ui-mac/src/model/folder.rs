//! Folders: named, collapsible groups of tabs inside a space's Pinned section
//! or its tab list.
//!
//! A section's list stays the one order of its tabs. A folder names some of
//! them, and those tabs always sit together, where the folder's first tab is.
//! [`tidy`] restores that after any change. One level only: a folder holds tabs,
//! never folders. A folder lives while it holds a tab, so moving its last tab
//! out removes it. See ADR 0013 and ADR 0045.

use tandem_core::TabId;

use super::space::Section;

/// Name a new folder gets until the human renames it.
pub const NEW_FOLDER_NAME: &str = "New folder";

/// Identifier of a folder. Unique within a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FolderId(pub(super) u64);

/// A named group of tabs in one section of a space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub(super) id: FolderId,
    pub(super) name: String,
    pub(super) collapsed: bool,
    /// The section it sits in: Pinned or Tabs, see [`Section::holds_folders`].
    pub(super) section: Section,
    /// Member tabs in their section's order.
    pub(super) tabs: Vec<TabId>,
}

impl Folder {
    pub(super) fn new(
        id: FolderId,
        name: impl Into<String>,
        section: Section,
        tabs: Vec<TabId>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            collapsed: false,
            section,
            tabs,
        }
    }

    /// This folder's ID.
    #[must_use]
    pub fn id(&self) -> FolderId {
        self.id
    }

    /// Display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// True when the folder shows only its header, and its active tab if it has it.
    #[must_use]
    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Member tabs in sidebar order.
    #[must_use]
    pub fn tabs(&self) -> &[TabId] {
        &self.tabs
    }

    /// The section the folder sits in: Pinned or Tabs.
    #[must_use]
    pub fn section(&self) -> Section {
        self.section
    }
}

/// One line of a section at the top level: a loose tab or a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionEntry {
    /// A tab in no folder.
    Tab(TabId),
    /// A folder, with its tabs under it.
    Folder(FolderId),
}

/// Restores the folder rules on one section's list and its folders: members
/// must be in the list and in one folder only, empty folders go, and each
/// folder's tabs sit together at its first tab's place, in their list order.
/// Every folder passed belongs to the section of `pinned`.
pub(super) fn tidy(pinned: &mut Vec<TabId>, folders: &mut Vec<Folder>) {
    let mut claimed: Vec<TabId> = Vec::new();
    for folder in folders.iter_mut() {
        folder
            .tabs
            .retain(|t| pinned.contains(t) && !claimed.contains(t));
        claimed.extend(folder.tabs.iter().copied());
    }
    folders.retain(|f| !f.tabs.is_empty());

    let folder_of = |tab: TabId| folders.iter().position(|f| f.tabs.contains(&tab));
    let mut order = Vec::with_capacity(pinned.len());
    let mut placed = vec![false; folders.len()];
    for tab in pinned.iter().copied() {
        match folder_of(tab) {
            None => order.push(tab),
            Some(i) if !placed[i] => {
                placed[i] = true;
                order.extend(
                    pinned
                        .iter()
                        .copied()
                        .filter(|t| folders[i].tabs.contains(t)),
                );
            }
            Some(_) => {}
        }
    }
    *pinned = order;
    for folder in folders.iter_mut() {
        folder.tabs = pinned
            .iter()
            .copied()
            .filter(|t| folder.tabs.contains(t))
            .collect();
    }
    // Sidebar order of folders follows the pinned list.
    folders.sort_by_key(|f| {
        pinned
            .iter()
            .position(|t| f.tabs.first() == Some(t))
            .unwrap_or(usize::MAX)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<TabId> {
        (0..n).map(|_| TabId::new()).collect()
    }

    #[test]
    fn members_gather_at_the_first_member() {
        let t = ids(5);
        let mut pinned = t.clone();
        let mut folders = vec![Folder::new(
            FolderId(1),
            "F",
            Section::Pinned,
            vec![t[3], t[1]],
        )];
        tidy(&mut pinned, &mut folders);
        assert_eq!(pinned, vec![t[0], t[1], t[3], t[2], t[4]]);
        assert_eq!(folders[0].tabs, vec![t[1], t[3]]);
    }

    #[test]
    fn empty_folders_and_strays_go() {
        let t = ids(3);
        let stray = TabId::new();
        let mut pinned = t.clone();
        let mut folders = vec![
            Folder::new(FolderId(1), "Gone", Section::Pinned, vec![stray]),
            Folder::new(FolderId(2), "Kept", Section::Pinned, vec![t[2], stray]),
            Folder::new(FolderId(3), "Twice", Section::Pinned, vec![t[2]]),
        ];
        tidy(&mut pinned, &mut folders);
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].id, FolderId(2));
        assert_eq!(folders[0].tabs, vec![t[2]]);
        assert_eq!(pinned, t);
    }

    #[test]
    fn folders_sort_by_where_they_sit() {
        let t = ids(4);
        let mut pinned = t.clone();
        let mut folders = vec![
            Folder::new(FolderId(1), "Late", Section::Pinned, vec![t[3]]),
            Folder::new(FolderId(2), "Early", Section::Pinned, vec![t[0]]),
        ];
        tidy(&mut pinned, &mut folders);
        let names: Vec<_> = folders.iter().map(Folder::name).collect();
        assert_eq!(names, ["Early", "Late"]);
    }
}
