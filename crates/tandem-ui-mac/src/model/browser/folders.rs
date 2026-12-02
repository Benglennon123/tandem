//! Folders in a space's Pinned section and tab list: making, naming, folding
//! and deleting them, and moving tabs and folders around. The rules live in
//! `model::folder`. See ADR 0013 and ADR 0045.

use tandem_core::TabId;

use super::super::folder::{Folder, NEW_FOLDER_NAME};
use super::{Browser, FolderId, Section};
use crate::UiMacError;

impl Browser {
    /// Makes a folder of `tabs` in `section`, Pinned or Tabs, moving any that
    /// sit elsewhere into it. It sits where the first tab was in that section,
    /// or at the end of it. Agent tabs, Essentials and tabs of other spaces than
    /// the first tab's are left out. Returns the new folder, or `None` when no
    /// tab could join or the section holds no folders.
    pub fn new_folder(
        &mut self,
        tabs: &[TabId],
        section: Section,
        name: Option<&str>,
    ) -> Result<Option<FolderId>, UiMacError> {
        let Some(first) = tabs.first().copied() else {
            return Ok(None);
        };
        if !section.holds_folders() {
            return Ok(None);
        }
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
        let list = self.spaces[index].section(section);
        let anchor = if list.contains(&chosen[0]) {
            list.iter().take_while(|t| **t != chosen[0]).count()
        } else {
            list.len()
        };
        // Tabs above the anchor that join the folder no longer count.
        let anchor = anchor - list[..anchor].iter().filter(|t| chosen.contains(t)).count();
        for tab in &chosen {
            self.move_to(*tab, section, usize::MAX)?;
        }
        let id = FolderId(self.next_folder);
        self.next_folder += 1;
        let name = name.map_or(NEW_FOLDER_NAME, str::trim);
        let space = &mut self.spaces[index];
        space
            .folders
            .push(Folder::new(id, name, section, chosen.clone()));
        space.tidy_folders();
        self.move_folder(id, section, anchor);
        tracing::debug!(folder = id.0, ?section, tabs = chosen.len(), "folder made");
        Ok(Some(id))
    }

    /// Makes a folder of `tabs` where the first one is: in the tab list for a
    /// tab there, in the Pinned section for any other. As "New folder with tab"
    /// and a hold over a row do.
    pub fn new_folder_here(
        &mut self,
        tabs: &[TabId],
        name: Option<&str>,
    ) -> Result<Option<FolderId>, UiMacError> {
        let section = match tabs.first().and_then(|t| self.position(*t)) {
            Some((Section::Tabs, _)) => Section::Tabs,
            _ => Section::Pinned,
        };
        self.new_folder(tabs, section, name)
    }

    /// Index of the space holding a folder.
    fn folder_space(&self, folder: FolderId) -> Option<usize> {
        self.spaces.iter().position(|s| s.folder(folder).is_some())
    }

    /// The section a folder sits in, if this browser holds it.
    #[must_use]
    pub fn folder_section(&self, folder: FolderId) -> Option<Section> {
        self.spaces
            .iter()
            .find_map(|s| s.folder(folder))
            .map(Folder::section)
    }

    /// True when a tab sits in a folder.
    #[must_use]
    pub fn in_folder(&self, tab: TabId) -> bool {
        self.spaces.iter().any(|s| s.folder_of(tab).is_some())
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
    /// "Reopen closed tab" brings back, folder and all. Without, they stay
    /// where they are, loose. Returns the tabs closed.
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

    /// Moves a tab to `index` of `section` in its space, counted once it has
    /// left its old place, inside `folder` or loose when `None`. A folder
    /// decides the section itself. A tab from elsewhere, an Essential included,
    /// is pinned or unpinned on the way. Agent tabs stay put.
    pub fn move_to_folder(
        &mut self,
        tab: TabId,
        section: Section,
        folder: Option<FolderId>,
        index: usize,
    ) -> Result<(), UiMacError> {
        let section = folder
            .and_then(|f| self.folder_section(f))
            .unwrap_or(section);
        self.move_to(tab, section, index)?;
        let Some(folder) = folder else {
            return Ok(());
        };
        let Some(space) = self.space_index_of(tab).map(|i| &mut self.spaces[i]) else {
            return Ok(());
        };
        if space.section(section).contains(&tab)
            && let Some(f) = space.folder_mut(folder)
        {
            f.tabs.push(tab);
            space.tidy_folders();
        }
        Ok(())
    }

    /// Takes a tab out of its folder, to just below the folder, loose.
    /// Returns false for a tab in no folder.
    pub fn leave_folder(&mut self, tab: TabId) -> Result<bool, UiMacError> {
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let space = &self.spaces[index];
        let Some(folder) = space.folder_of(tab).and_then(|f| space.folder(f)) else {
            return Ok(false);
        };
        let section = folder.section;
        let last = folder.tabs.last().copied().unwrap_or(tab);
        let list = space.section(section);
        let end = list.iter().position(|t| *t == last).unwrap_or(0);
        self.move_to_folder(tab, section, None, end)?;
        Ok(true)
    }

    /// Moves a folder and its tabs so they start at `index` of `section`,
    /// counted without the folder's own tabs. Crossing between Pinned and the
    /// tab list pins or unpins every tab in it. Other sections are ignored.
    pub fn move_folder(&mut self, folder: FolderId, section: Section, index: usize) {
        if !section.holds_folders() {
            return;
        }
        let Some(space_index) = self.folder_space(folder) else {
            return;
        };
        let space = &mut self.spaces[space_index];
        let members = space
            .folder(folder)
            .map(|f| f.tabs.clone())
            .unwrap_or_default();
        for tab in &members {
            if let Some((from, at)) = space.position(*tab)
                && let Some(list) = space.section_mut(from)
            {
                list.remove(at);
            }
        }
        let Some(list) = space.section_mut(section) else {
            return;
        };
        let at = index.min(list.len());
        list.splice(at..at, members.iter().copied());
        space.set_collapsed(section, false);
        if let Some(f) = space.folder_mut(folder) {
            f.section = section;
        }
        space.tidy_folders();
        for tab in members {
            self.placed(tab, section);
        }
    }

    /// Pins a folder of the tab list, to the end of Pinned, or unpins a pinned
    /// one, to the top of the tab list, as pinning a tab does.
    pub fn set_folder_pinned(&mut self, folder: FolderId, pinned: bool) {
        let Some(index) = self.folder_space(folder) else {
            return;
        };
        let (section, at) = if pinned {
            (Section::Pinned, usize::MAX)
        } else {
            (Section::Tabs, 0)
        };
        if self.spaces[index].folder(folder).map(Folder::section) != Some(section) {
            self.move_folder(folder, section, at);
        }
    }

    /// Puts `tab`, new in the tab list, in the folder `beside` sits in there,
    /// so a copy or a tab opened from a folder stays with it.
    pub(super) fn join_folder_of(&mut self, tab: TabId, beside: TabId) {
        let Some(space) = self.space_index_of(tab).map(|i| &mut self.spaces[i]) else {
            return;
        };
        let folder = space
            .folder_of(beside)
            .filter(|f| space.folder(*f).is_some_and(|f| f.section == Section::Tabs));
        if let Some(f) = folder.and_then(|f| space.folder_mut(f)) {
            f.tabs.push(tab);
        }
        space.tidy_folders();
    }
}

#[cfg(test)]
mod tests {
    use super::super::SectionEntry;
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
        let f = b
            .new_folder(&[ids[1], ids[3]], Section::Pinned, None)
            .unwrap()
            .unwrap();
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
        assert_eq!(
            b.new_folder(&[agent, ids[0]], Section::Pinned, Some("x")),
            Ok(None)
        );
        assert_eq!(b.new_folder(&[], Section::Pinned, None), Ok(None));
        assert!(b.active_space().folders().is_empty());
    }

    #[test]
    fn rename_fold_and_delete_keeping_tabs() {
        let (mut b, ids) = browser_with(2);
        let f = b
            .new_folder(&ids, Section::Pinned, Some(" Work "))
            .unwrap()
            .unwrap();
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
        let f = b
            .new_folder(&ids[1..], Section::Pinned, Some("Trip"))
            .unwrap()
            .unwrap();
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
        let f = b
            .new_folder(&[ids[0]], Section::Pinned, None)
            .unwrap()
            .unwrap();
        b.move_to_folder(ids[1], Section::Pinned, Some(f), 0)
            .unwrap();
        assert_eq!(
            b.active_space().folder(f).unwrap().tabs(),
            &[ids[1], ids[0]]
        );
        b.move_to_folder(ids[2], Section::Pinned, None, 0).unwrap();
        assert_eq!(b.active_space().pinned(), &[ids[2], ids[1], ids[0]]);
        assert_eq!(b.active_space().folder_of(ids[2]), None);
        b.set_pinned(ids[0], false).unwrap();
        b.move_to_folder(ids[1], Section::Pinned, None, 0).unwrap();
        assert!(b.active_space().folders().is_empty());
    }

    #[test]
    fn leaving_a_folder_lands_just_below_it() {
        let (mut b, ids) = browser_with(4);
        for t in &ids {
            b.set_pinned(*t, true).unwrap();
        }
        let f = b
            .new_folder(&ids[..3], Section::Pinned, None)
            .unwrap()
            .unwrap();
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
        let f = b
            .new_folder(&[ids[2], ids[3]], Section::Pinned, None)
            .unwrap()
            .unwrap();
        b.move_folder(f, Section::Pinned, 0);
        assert_eq!(b.active_space().pinned(), &[ids[2], ids[3], ids[0], ids[1]]);
        b.move_folder(f, Section::Pinned, 1);
        assert_eq!(b.active_space().pinned(), &[ids[0], ids[2], ids[3], ids[1]]);
        let entries = b.active_space().entries(Section::Pinned);
        assert_eq!(
            entries,
            vec![
                SectionEntry::Tab(ids[0]),
                SectionEntry::Folder(f),
                SectionEntry::Tab(ids[1]),
            ]
        );
    }

    #[test]
    fn unpinning_or_moving_space_leaves_the_folder() {
        let (mut b, ids) = browser_with(3);
        let work = b.add_space("Work");
        let f = b.new_folder(&ids, Section::Pinned, None).unwrap().unwrap();
        b.set_pinned(ids[0], false).unwrap();
        assert_eq!(b.active_space().folder(f).unwrap().tabs(), &ids[1..]);
        b.move_to_space(ids[1], work).unwrap();
        assert_eq!(b.space(work).unwrap().pinned(), &[ids[1]]);
        assert!(b.space(work).unwrap().folders().is_empty());
        assert_eq!(b.active_space().folder(f).unwrap().tabs(), &[ids[2]]);
    }

    #[test]
    fn a_folder_in_the_tab_list_keeps_its_tabs_unpinned_in_place() {
        let (mut b, ids) = browser_with(4);
        let f = b
            .new_folder(&[ids[1], ids[3]], Section::Tabs, Some("Shop"))
            .unwrap()
            .unwrap();
        let space = b.active_space();
        assert_eq!(space.tabs(), &[ids[0], ids[1], ids[3], ids[2]]);
        assert!(space.pinned().is_empty());
        assert_eq!(space.folder(f).unwrap().section(), Section::Tabs);
        assert!(b.tab(ids[1]).unwrap().pinned_url.is_none());
        assert_eq!(
            space.entries(Section::Tabs),
            vec![
                SectionEntry::Tab(ids[0]),
                SectionEntry::Folder(f),
                SectionEntry::Tab(ids[2]),
            ]
        );
        assert_eq!(b.new_folder(&[ids[0]], Section::Agents, None), Ok(None));
    }

    #[test]
    fn new_folder_here_follows_the_first_tab() {
        let (mut b, ids) = browser_with(2);
        b.set_pinned(ids[0], true).unwrap();
        let pinned = b.new_folder_here(&[ids[0]], None).unwrap().unwrap();
        let loose = b.new_folder_here(&[ids[1]], None).unwrap().unwrap();
        assert_eq!(b.folder_section(pinned), Some(Section::Pinned));
        assert_eq!(b.folder_section(loose), Some(Section::Tabs));
        assert_eq!(b.active_space().folders()[1].id(), loose);
    }

    #[test]
    fn a_folder_crosses_between_pinned_and_the_tab_list_whole() {
        let (mut b, ids) = browser_with(4);
        b.set_pinned(ids[0], true).unwrap();
        let f = b
            .new_folder(&ids[2..], Section::Tabs, None)
            .unwrap()
            .unwrap();
        b.move_folder(f, Section::Pinned, 0);
        let space = b.active_space();
        assert_eq!(space.pinned(), &[ids[2], ids[3], ids[0]]);
        assert_eq!(space.tabs(), &[ids[1]]);
        assert_eq!(space.folder(f).unwrap().section(), Section::Pinned);
        assert!(b.tab(ids[3]).unwrap().pinned_url.is_some());

        b.set_folder_pinned(f, false);
        let space = b.active_space();
        assert_eq!(space.tabs(), &[ids[2], ids[3], ids[1]]);
        assert_eq!(space.folder(f).unwrap().tabs(), &ids[2..]);
        assert!(b.tab(ids[2]).unwrap().pinned_url.is_none());
        b.move_folder(f, Section::Agents, 0);
        assert_eq!(b.folder_section(f), Some(Section::Tabs), "agents never");
    }

    #[test]
    fn a_tab_dropped_in_a_tab_list_folder_unpins_and_joins() {
        let (mut b, ids) = browser_with(3);
        b.set_pinned(ids[0], true).unwrap();
        let f = b
            .new_folder(&[ids[1]], Section::Tabs, None)
            .unwrap()
            .unwrap();
        b.move_to_folder(ids[0], Section::Pinned, Some(f), 0)
            .unwrap();
        let space = b.active_space();
        assert!(space.pinned().is_empty());
        assert_eq!(space.folder(f).unwrap().tabs(), &[ids[0], ids[1]]);
        assert!(b.tab(ids[0]).unwrap().pinned_url.is_none());
        assert_eq!(b.leave_folder(ids[1]), Ok(true));
        assert_eq!(b.active_space().tabs(), &[ids[0], ids[1], ids[2]]);
        b.set_pinned(ids[0], true).unwrap();
        assert!(
            b.active_space().folders().is_empty(),
            "last one out ends it"
        );
    }

    #[test]
    fn copies_and_tabs_opened_from_a_folder_stay_in_it() {
        let (mut b, ids) = browser_with(2);
        let f = b
            .new_folder(&[ids[0]], Section::Tabs, None)
            .unwrap()
            .unwrap();
        let copy = b.duplicate(ids[0]).unwrap();
        let below = b.insert_below(super::super::Tab::new("https://n.test/", ""), ids[0]);
        let space = b.active_space();
        assert_eq!(space.folder(f).unwrap().tabs(), &[ids[0], below, copy]);
        assert_eq!(space.tabs(), &[ids[0], below, copy, ids[1]]);
    }

    #[test]
    fn bulk_closes_keep_folders_and_reopen_brings_one_back() {
        let (mut b, ids) = browser_with(4);
        let f = b
            .new_folder(&ids[1..3], Section::Tabs, Some("Keep"))
            .unwrap()
            .unwrap();
        assert_eq!(b.clearable_tabs(), vec![ids[0], ids[3]]);
        assert_eq!(b.tabs_below(ids[0]), vec![ids[3]]);
        assert_eq!(b.other_tabs(ids[3]), vec![ids[0]]);
        assert_eq!(b.delete_folder(f, true), vec![ids[1], ids[2]]);
        assert!(b.active_space().folders().is_empty());
        b.reopen_closed();
        let space = b.active_space();
        assert_eq!(space.tabs(), ids.as_slice());
        assert_eq!(space.folders()[0].section(), Section::Tabs);
        assert_eq!(space.folders()[0].tabs(), &ids[1..3]);
    }
}
