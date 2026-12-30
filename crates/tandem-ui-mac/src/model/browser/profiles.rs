//! Which profile each space and tab loads in. See [`crate::model::profile`].
//!
//! Every space is its own profile: [`Browser::new_space`] makes one with it,
//! and the first space of a new browser uses Default. A tab loads in its
//! space's profile. Each profile has its own Essentials, and an Essential loads
//! in its grid's profile. A page made in one profile cannot move to another:
//! when a tab moves to a space of another profile, [`Browser::stale_views`]
//! names it so the chrome drops its page and loads it again in the new one.

use tandem_core::{SessionId, TabId};

use super::super::profile::Profiles;
use super::{Browser, SpaceId};

impl Browser {
    /// The window's named profiles.
    #[must_use]
    pub fn profiles(&self) -> &Profiles {
        &self.profiles
    }

    /// Adds a profile with a known session, as a saved session restores it.
    pub(crate) fn restore_profile(&mut self, session: SessionId, name: &str) {
        self.profiles.insert(session, name);
    }

    /// Gives a restored space the profile it was saved with. An unknown
    /// profile, or a space this browser does not hold, changes nothing.
    pub(crate) fn restore_space_profile(&mut self, space: SpaceId, profile: Option<SessionId>) {
        if !self.profiles.contains(profile) {
            return;
        }
        if let Some(space) = self.spaces.iter_mut().find(|s| s.id == space) {
            space.profile = profile;
        }
    }

    /// The profile a tab loads in: its grid's for an Essential, else its
    /// space's, or Default for tabs this browser does not hold.
    #[must_use]
    pub fn profile_of(&self, tab: TabId) -> Option<SessionId> {
        if let Some((profile, _)) = self.essentials.find(tab) {
            return profile;
        }
        self.spaces
            .iter()
            .find(|s| s.position(tab).is_some())
            .and_then(|s| s.profile)
    }

    /// Of tabs whose page was made in a given profile, the ones that belong to
    /// another profile now. Their pages must load again. Tabs gone are left out.
    pub fn stale_views(
        &self,
        views: impl IntoIterator<Item = (TabId, Option<SessionId>)>,
    ) -> Vec<TabId> {
        views
            .into_iter()
            .filter(|(tab, made_in)| {
                self.tabs.contains_key(tab) && self.profile_of(*tab) != *made_in
            })
            .map(|(tab, _)| tab)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Section;
    use super::*;

    #[test]
    fn restored_spaces_take_known_profiles_only() {
        let mut b = Browser::default();
        let home = b.active_space().id();
        b.restore_space_profile(home, Some(SessionId::new()));
        assert_eq!(b.active_space().profile(), None);
        let work = SessionId::new();
        b.restore_profile(work, "Work");
        b.restore_space_profile(home, Some(work));
        assert_eq!(b.active_space().profile(), Some(work));
    }

    #[test]
    fn essentials_load_in_their_grids_profile() {
        let mut b = Browser::default();
        b.new_space("Work");
        let work = b.active_space().profile();
        let tab = b.open_tab("https://mail.test/", "");
        assert_eq!(b.profile_of(tab), work);
        b.add_essential(tab, 0).unwrap();
        assert_eq!(b.profile_of(tab), work);
        assert_eq!(b.essentials_of(work), &[tab]);
        assert!(b.essentials_of(None).is_empty());
    }

    #[test]
    fn each_space_has_its_own_grid() {
        let mut b = Browser::default();
        let mail = b.open_tab("https://mail.test/", "");
        b.add_essential(mail, 0).unwrap();
        let office = b.new_space("Office");
        let docs = b
            .add_tab(office, Section::Essentials, "https://docs.test/", "", true)
            .unwrap();

        b.switch_space(0);
        assert_eq!(b.essentials(), &[mail], "Default's grid");
        b.switch_space(1);
        assert_eq!(b.essentials(), &[docs], "Office's grid");
        assert_eq!(b.sidebar_order(), vec![docs]);

        // Showing an Essential from another space goes to its own space.
        b.switch_space(0);
        b.activate(docs).unwrap();
        assert_eq!(b.active_space().id(), office);
        assert_eq!(b.all_essentials().collect::<Vec<_>>(), vec![mail, docs]);
    }

    #[test]
    fn moving_to_another_profile_makes_views_stale() {
        let mut b = Browser::default();
        let a = b.open_tab("https://a.test/", "");
        let c = b.open_tab("https://c.test/", "");
        let gone = TabId::new();
        let views = || [(a, None), (c, None), (gone, None)];
        assert!(b.stale_views(views()).is_empty());

        let space = b.new_space("Work");
        let work = b.space(space).unwrap().profile();
        b.move_to_space(a, space).unwrap();
        assert_eq!(b.stale_views(views()), vec![a]);
        assert!(b.stale_views([(a, work), (c, None)]).is_empty());
    }

    #[test]
    fn a_tab_from_another_window_loads_again_unless_it_keeps_its_profile() {
        let mut from = Browser::default();
        from.new_space("Work");
        let work = from.active_space().profile();
        let tab = from.open_tab("https://mail.test/", "");
        let made_in = from.profile_of(tab);
        assert_eq!(made_in, work);
        let moved = from.detach(tab).unwrap();
        assert_eq!(
            from.profile_of(tab),
            None,
            "read the profile before the tab goes"
        );

        let mut to = Browser::default();
        to.attach(moved);
        assert_eq!(to.stale_views([(tab, made_in)]), vec![tab]);

        let moved = to.detach(tab).unwrap();
        from.attach(moved);
        assert!(from.stale_views([(tab, made_in)]).is_empty());
    }
}
