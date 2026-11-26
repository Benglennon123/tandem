//! Folders in a space's Pinned section: making, naming, folding and deleting
//! them, and moving tabs and folders around. The rules live in `model::folder`.

use tandem_core::TabId;

use super::super::folder::{Folder, NEW_FOLDER_NAME};
use super::{Browser, FolderId, Section};
use crate::UiMacError;

impl Browser {
    /// Makes a folder of `tabs` in the Pinned section, pinning any that are not.
    /// It sits where the first tab was pinned, or at the end of the section.
    /// Agent tabs, Essentials and tabs of other spaces than the first tab's are
    /// left out. Returns the new folder, or `None` when no tab could join.
    pub fn new_folder(
        &mut self,
        tabs: &[TabId],
        name: Option<&str>,
    ) -> Result<Option<FolderId>, UiMacError> {
        let Some(first) = tabs.first().copied() else {
            return Ok(None);
        };
        let index = self
            .space_index_of(first)
            .ok_or(UiMacError::UnknownTab(first))?;
        let chosen: Vec<TabId> = tabs
            .iter()
            .copied()
            .filter(|t| {
                self.tab(*t).is_some_and(|t| t.agent.is_none())
                    && !self.is_essential(*t)
                    && self.spaces[index].position(*t).is_some()
            })
            .collect();
        if chosen.is_empty() {
            return Ok(None);
        }
        let pinned = self.spaces[index].pinned();
        let anchor = if pinned.contains(&chosen[0]) {
            pinned.iter().take_while(|t| **t != chosen[0]).count()
        } else {
            pinned.len()
        };
        // Pinned tabs above the anchor that join the folder no longer count.
        let anchor = anchor
            - pinned[..anchor]
                .iter()
                .filter(|t| chosen.contains(t))
                .count();
        for tab in &chosen {
            self.move_to(*tab, Section::Pinned, usize::MAX)?;
        }
        let id = FolderId(self.next_folder);
        self.next_folder += 1;
        let name = name.map_or(NEW_FOLDER_NAME, str::trim);
        let space = &mut self.spaces[index];
        space.folders.push(Folder::new(id, name, chosen.clone()));
        space.tidy_folders();
        self.move_folder(id, anchor);
        tracing::debug!(folder = id.0, tabs = chosen.len(), "folder made");
        Ok(Some(id))
    }

    /// Index of the space holding a folder.
    fn folder_space(&self, folder: FolderId) -> Option<usize> {
        self.spaces.iter().position(|s| s.folder(folder).is_some())
    }

    /// Renames a folder. Blank names are ignored. Returns true when it changed.
    pub fn rename_folder(&mut self, folder: FolderId, name: &str) -> bool {
        let name = name.trim();
        let Some(index) = self.folder_space(folder) else {
            return false;
        };
        match self.spaces[index].folder_mut(folder) {
            Some(f) if !name.is_empty() && f.name != name => {
                f.name = name.to_owned();
                true
            }
            _ => false,
        }
    }

    /// Folds or unfolds a folder.
    pub fn toggle_folder(&mut self, folder: FolderId) {
        if let Some(index) = self.folder_space(folder)
            && let Some(f) = self.spaces[index].folder_mut(folder)
        {
            f.collapsed = !f.collapsed;
        }
    }

    /// Deletes a folder. With `close`, its tabs close too, as one batch that
    /// "Reopen closed tab" brings back, folder and all. Without, they stay pinned
    /// where they are. Returns the tabs closed.
    pub fn delete_folder(&mut self, folder: FolderId, close: bool) -> Vec<TabId> {
        let Some(index) = self.folder_space(folder) else {
            return Vec::new();
        };
        let tabs = self.spaces[index]
            .folder(folder)
            .map(|f| f.tabs.clone())
            .unwrap_or_default();
        tracing::debug!(folder = folder.0, close, "folder deleted");
        if close {
            return self.close_many(&tabs);
        }
        self.spaces[index].folders.retain(|f| f.id != folder);
        Vec::new()
    }

    /// Moves a tab to `index` of its space's pinned list, counted once it has left
    /// its old place, inside `folder` or loose when `None`. A tab from elsewhere,
    /// an Essential included, is pinned on the way. Agent tabs stay put.
    pub fn move_to_folder(
        &mut self,
        tab: TabId,
        folder: Option<FolderId>,
        index: usize,
    ) -> Result<(), UiMacError> {
        self.move_to(tab, Section::Pinned, index)?;
        let Some(folder) = folder else {
            return Ok(());
        };
        let Some(space) = self.space_index_of(tab).map(|i| &mut self.spaces[i]) else {
            return Ok(());
        };
        if space.pinned().contains(&tab)
            && let Some(f) = space.folder_mut(folder)
        {
            f.tabs.push(tab);
            space.tidy_folders();
        }
        Ok(())
    }

    /// Takes a pinned tab out of its folder, to just below the folder, loose.
    /// Returns false for a tab in no folder.
    pub fn leave_folder(&mut self, tab: TabId) -> Result<bool, UiMacError> {
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let space = &self.spaces[index];
        let Some(folder) = space.folder_of(tab).and_then(|f| space.folder(f)) else {
            return Ok(false);
        };
        let last = folder.tabs.last().copied().unwrap_or(tab);
        let end = space.pinned().iter().position(|t| *t == last).unwrap_or(0);
        self.move_to_folder(tab, None, end)?;
        Ok(true)
    }

    /// Moves a folder and its tabs so they start at `index` of the pinned list,
    /// counted without the folder's own tabs.
    pub fn move_folder(&mut self, folder: FolderId, index: usize) {
        let Some(space) = self.folder_space(folder).map(|i| &mut self.spaces[i]) else {
            return;
        };
        let members = space
            .folder(folder)
            .map(|f| f.tabs.clone())
            .unwrap_or_default();
        let Some(list) = space.section_mut(Section::Pinned) else {
            return;
        };
        list.retain(|t| !members.contains(t));
        let at = index.min(list.len());
        list.splice(at..at, members);
        space.tidy_folders();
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
    fn new_folder_pins_its_tabs_where_the_first_was() {
        let (mut b, ids) = browser_with(4);
        b.set_pinned(ids[0], true).unwrap();
        b.set_pinned(ids[1], true).unwrap();
        let f = b.new_folder(&[ids[1], ids[3]], None).unwrap().unwrap();
        let space = b.active_space();
        assert_eq!(space.pinned(), &[ids[0], ids[1], ids[3]]);
        assert_eq!(space.folder(f).unwrap().tabs(), &[ids[1], ids[3]]);
        assert_eq!(space.folder(f).unwrap().name(), NEW_FOLDER_NAME);
        assert_eq!(space.folder_of(ids[3]), Some(f));
        assert!(b.tab(ids[3]).unwrap().pinned_url.is_some());
        assert_eq!(space.tabs(), &[ids[2]]);
    }

    #[test]
    fn agents_and_essentials_stay_out() {
        let (mut b, ids) = browser_with(1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.add_essential(ids[0], 0).unwrap();
        assert_eq!(b.new_folder(&[agent, ids[0]], Some("x")), Ok(None));
        assert_eq!(b.new_folder(&[], None), Ok(None));
        assert!(b.active_space().folders().is_empty());
    }

    #[test]
    fn rename_fold_and_delete_keeping_tabs() {
        let (mut b, ids) = browser_with(2);
        let f = b.new_folder(&ids, Some(" Work ")).unwrap().unwrap();
        assert_eq!(b.active_space().folder(f).unwrap().name(), "Work");
        assert!(!b.rename_folder(f, "   "));
        assert!(b.rename_folder(f, "Mail"));
        b.toggle_folder(f);
        assert!(b.active_space().folder(f).unwrap().is_collapsed());
        assert!(b.delete_folder(f, false).is_empty());
        assert!(b.active_space().folders().is_empty());
        assert_eq!(b.active_space().pinned(), ids.as_slice());
    }

    #[test]
    fn deleting_with_its_tabs_reopens_as_a_folder() {
        let (mut b, ids) = browser_with(3);
        b.set_pinned(ids[0], true).unwrap();
        let f = b.new_folder(&ids[1..], Some("Trip")).unwrap().unwrap();
        assert_eq!(b.delete_folder(f, true), vec![ids[1], ids[2]]);
        assert_eq!(b.active_space().pinned(), &[ids[0]]);
        assert!(b.active_space().folders().is_empty());
        b.reopen_closed();
        let space = b.active_space();
        assert_eq!(space.pinned(), &[ids[0], ids[1], ids[2]]);
        assert_eq!(space.folders().len(), 1);
        assert_eq!(space.folders()[0].name(), "Trip");
        assert_eq!(space.folders()[0].tabs(), &[ids[1], ids[2]]);
    }

    #[test]
    fn tabs_move_in_and_out_and_the_last_one_out_ends_it() {
        let (mut b, ids) = browser_with(3);
        let f = b.new_folder(&[ids[0]], None).unwrap().unwrap();
        b.move_to_folder(ids[1], Some(f), 0).unwrap();
        assert_eq!(
            b.active_space().folder(f).unwrap().tabs(),
            &[ids[1], ids[0]]
        );
        b.move_to_folder(ids[2], None, 0).unwrap();
        assert_eq!(b.active_space().pinned(), &[ids[2], ids[1], ids[0]]);
        assert_eq!(b.active_space().folder_of(ids[2]), None);
        b.set_pinned(ids[0], false).unwrap();
        b.move_to_folder(ids[1], None, 0).unwrap();
        assert!(b.active_space().folders().is_empty());
    }

    #[test]
    fn leaving_a_folder_lands_just_below_it() {
        let (mut b, ids) = browser_with(4);
        for t in &ids {
            b.set_pinned(*t, true).unwrap();
        }
        let f = b.new_folder(&ids[..3], None).unwrap().unwrap();
        assert_eq!(b.leave_folder(ids[0]), Ok(true));
        assert_eq!(b.active_space().pinned(), &[ids[1], ids[2], ids[0], ids[3]]);
        assert_eq!(b.active_space().folder(f).unwrap().tabs(), &ids[1..3]);
        assert_eq!(b.leave_folder(ids[0]), Ok(false));
    }

    #[test]
    fn folders_reorder_as_a_block() {
        let (mut b, ids) = browser_with(4);
        for t in &ids {
            b.set_pinned(*t, true).unwrap();
        }
        let f = b.new_folder(&[ids[2], ids[3]], None).unwrap().unwrap();
        b.move_folder(f, 0);
        assert_eq!(b.active_space().pinned(), &[ids[2], ids[3], ids[0], ids[1]]);
        b.move_folder(f, 1);
        assert_eq!(b.active_space().pinned(), &[ids[0], ids[2], ids[3], ids[1]]);
        let entries = b.active_space().pinned_entries();
        assert_eq!(
            entries,
            vec![
                super::super::PinnedEntry::Tab(ids[0]),
                super::super::PinnedEntry::Folder(f),
                super::super::PinnedEntry::Tab(ids[1]),
            ]
        );
    }

    #[test]
    fn unpinning_or_moving_space_leaves_the_folder() {
        let (mut b, ids) = browser_with(3);
        let work = b.add_space("Work");
        let f = b.new_folder(&ids, None).unwrap().unwrap();
        b.set_pinned(ids[0], false).unwrap();
        assert_eq!(b.active_space().folder(f).unwrap().tabs(), &ids[1..]);
        b.move_to_space(ids[1], work).unwrap();
        assert_eq!(b.space(work).unwrap().pinned(), &[ids[1]]);
        assert!(b.space(work).unwrap().folders().is_empty());
        assert_eq!(b.active_space().folder(f).unwrap().tabs(), &[ids[2]]);
    }
}
