//! Moving tabs around: pinning, reordering, other spaces, duplicates.

use tandem_core::TabId;

use super::{Browser, Section, SpaceId, Tab};
use crate::UiMacError;

impl Browser {
    /// Pins or unpins a tab. Pinned tabs join the end of the pinned group.
    /// Unpinned tabs go to the top of the working group.
    pub fn set_pinned(&mut self, tab: TabId, pinned: bool) -> Result<(), UiMacError> {
        self.toggle_section(tab, Section::Pinned, pinned)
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
        let (current, _) = self.position(tab).ok_or(UiMacError::UnknownTab(tab))?;
        if current.holds_agents() {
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
    ///
    /// Moving to Essentials adds the tab to its profile's grid, if it has room. An
    /// Essential moved to a section joins the space that shows it. A tab moved to a spot
    /// in the Pinned section lands loose, in no folder, see [`Browser::move_to_folder`].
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
            .in_agent_group();
        if !section.accepts(is_agent) {
            return Ok(());
        }
        if section.is_window_wide() {
            return self.add_essential(tab, index).map(|_| ());
        }
        let space_index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        if self.essentials.contains(tab) {
            self.release(tab, Some(space_index));
            self.essentials.remove(tab);
        } else {
            let split = self.spaces[space_index].split_of(tab);
            self.spaces[space_index].remove(tab);
            if let Some(split) = split {
                self.spaces[space_index].splits.push(split);
            }
        }
        let list = self.list_mut(space_index, section);
        let at = index.min(list.len());
        list.insert(at, tab);
        let space = &mut self.spaces[space_index];
        space.set_collapsed(section, false);
        space.tidy_folders();
        self.placed(tab, section);
        Ok(())
    }

    /// Folds or unfolds a section of the active space.
    pub fn toggle_collapsed(&mut self, section: Section) {
        let space = &mut self.spaces[self.active_space];
        let folded = space.is_collapsed(section);
        space.set_collapsed(section, !folded);
    }

    /// Moves a tab to the end of the same section in another space. The tab keeps
    /// its section, so a pinned tab stays pinned and an agent tab stays with the
    /// agents. This space shows its next tab, as on close. Moving to its own space
    /// does nothing, and neither does moving an Essential, which every space of its profile shows.
    /// A tab leaves its folder.
    pub fn move_to_space(&mut self, tab: TabId, to: SpaceId) -> Result<(), UiMacError> {
        let target = self.space_index(to)?;
        if self.essentials.contains(tab) {
            return Ok(());
        }
        let from = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        if from == target {
            return Ok(());
        }
        let (section, _) = self.leave_space(from, tab)?;
        self.list_mut(target, section).push(tab);
        let space = &mut self.spaces[target];
        space.set_collapsed(section, false);
        space.recent.push(tab);
        if space.active.is_none() {
            space.set_active(Some(tab));
        }
        tracing::debug!(%tab, space = target, "tab moved to another space");
        Ok(())
    }

    /// Opens a copy of a tab's page just below it and shows it. The copy is always
    /// the human's own tab, in the tab group: duplicating a pinned tab or an agent's
    /// tab gives a plain tab at the top of the group. A copy of a tab in a folder
    /// of the tab list joins that folder.
    pub fn duplicate(&mut self, tab: TabId) -> Result<TabId, UiMacError> {
        let source = self.tab(tab).ok_or(UiMacError::UnknownTab(tab))?;
        let mut copy = Tab::new(source.url.clone(), source.title.clone());
        copy.favicon.clone_from(&source.favicon);
        let id = copy.id;
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let at = match self.spaces[index].position(tab) {
            Some((Section::Tabs, i)) => i + 1,
            _ => 0,
        };
        self.list_mut(index, Section::Tabs).insert(at, id);
        let space = &mut self.spaces[index];
        space.set_collapsed(Section::Tabs, false);
        space.set_active(Some(id));
        self.active_space = index;
        self.tabs.insert(id, copy);
        self.join_folder_of(id, tab);
        tracing::debug!(%tab, copy = %id, "tab duplicated");
        Ok(id)
    }

    /// Switches to the space at `index`. Returns false if it does not exist or is already active.
    pub fn switch_space(&mut self, index: usize) -> bool {
        if index >= self.spaces.len() || index == self.active_space {
            return false;
        }
        self.active_space = index;
        true
    }

    /// Adds a space at the end, with a fresh profile of its own, and shows it.
    /// A blank name becomes "Space N".
    pub fn new_space(&mut self, name: &str) -> SpaceId {
        let name = match name.trim() {
            "" => format!("Space {}", self.spaces.len() + 1),
            n => n.to_owned(),
        };
        let profile = self.profiles.add_fresh(&name);
        let id = self.add_space(name);
        self.active_space = self.spaces.len() - 1;
        self.spaces[self.active_space].profile = Some(profile);
        tracing::info!(%profile, "space made with its own profile");
        id
    }

    /// Renames a space, and its profile with it. A blank or unchanged name
    /// changes nothing and returns false.
    pub fn rename_space(&mut self, id: SpaceId, name: &str) -> bool {
        let name = name.trim();
        let profile = match self.spaces.iter_mut().find(|s| s.id == id) {
            Some(space) if !name.is_empty() && space.name != name => {
                space.name = name.to_owned();
                space.profile
            }
            _ => return false,
        };
        if let Some(profile) = profile {
            self.profiles.rename(profile, name);
        }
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
    fn pinning_remembers_the_page_and_unpinning_forgets_it() {
        let (mut b, ids) = browser_with(1);
        b.set_pinned(ids[0], true).unwrap();
        let pinned = |b: &Browser| b.tab(ids[0]).and_then(|t| t.pinned_url.clone());
        assert_eq!(pinned(&b).as_deref(), Some("https://site0.test/"));
        b.move_to(ids[0], Section::Pinned, 0).unwrap();
        assert_eq!(pinned(&b).as_deref(), Some("https://site0.test/"));
        b.move_to(ids[0], Section::Tabs, 0).unwrap();
        assert_eq!(pinned(&b), None);
    }

    #[test]
    fn move_to_space_keeps_the_section_and_shows_the_next_tab() {
        let (mut b, ids) = browser_with(3);
        let work = b.add_space("Work");
        b.set_pinned(ids[0], true).unwrap();
        b.activate(ids[1]).unwrap();
        b.move_to_space(ids[1], work).unwrap();
        b.move_to_space(ids[0], work).unwrap();
        assert_eq!(b.active_space().tabs(), &[ids[2]]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[2]));
        let w = b.space(work).unwrap();
        assert_eq!(w.tabs(), &[ids[1]]);
        assert_eq!(w.pinned(), &[ids[0]]);
        assert_eq!(w.active(), Some(ids[1]));
        assert!(b.tab(ids[0]).unwrap().pinned_url.is_some());
        assert_eq!(b.active_space_index(), 0, "you stay where you are");

        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.move_to_space(agent, work).unwrap();
        assert_eq!(b.space(work).unwrap().section(Section::Agents), &[agent]);
        assert!(b.move_to_space(ids[2], SpaceId(99)).is_err());
    }

    #[test]
    fn duplicate_lands_below_as_a_plain_tab() {
        let (mut b, ids) = browser_with(2);
        let copy = b.duplicate(ids[0]).unwrap();
        assert_eq!(b.active_space().tabs(), &[ids[0], copy, ids[1]]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(copy));
        assert_eq!(b.tab(copy).unwrap().url, "https://site0.test/");

        b.set_pinned(ids[1], true).unwrap();
        let pinned_copy = b.duplicate(ids[1]).unwrap();
        assert_eq!(b.active_space().tabs()[0], pinned_copy);
        assert_eq!(b.tab(pinned_copy).unwrap().pinned_url, None);

        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let agent_copy = b.duplicate(agent).unwrap();
        assert!(b.tab(agent_copy).unwrap().agent.is_none());
        assert_eq!(b.position(agent_copy), Some((Section::Tabs, 0)));
    }

    #[test]
    fn new_spaces_show_and_take_a_name() {
        let mut b = Browser::default();
        let work = b.new_space("  Work ");
        assert_eq!(b.active_space().name(), "Work");
        assert_eq!(b.active_space().id(), work);
        b.new_space("   ");
        assert_eq!(b.active_space().name(), "Space 3");
        assert!(b.rename_space(work, "Side"));
        assert!(!b.rename_space(work, "Side"), "same name changes nothing");
        assert!(!b.rename_space(work, " "));
        assert_eq!(b.space(work).unwrap().name(), "Side");
    }

    #[test]
    fn every_new_space_is_its_own_profile() {
        let mut b = Browser::default();
        assert_eq!(
            b.active_space().profile(),
            None,
            "the first space is Default"
        );
        let work = b.new_space("Work");
        let play = b.new_space("Work");
        let (w, p) = (
            b.space(work).unwrap().profile(),
            b.space(play).unwrap().profile(),
        );
        assert!(w.is_some() && p.is_some());
        assert_ne!(w, p, "a space never shares a profile");
        assert_eq!(b.profiles().get(w.unwrap()).unwrap().name(), "Work");
        assert!(b.rename_space(play, "Play"));
        assert_eq!(b.profiles().get(p.unwrap()).unwrap().name(), "Play");
        let mail = b.open_tab("https://mail.test/", "");
        b.add_essential(mail, 0).unwrap();
        b.switch_space(1);
        assert!(
            b.essentials().is_empty(),
            "each space has its own Essentials"
        );
    }
}
