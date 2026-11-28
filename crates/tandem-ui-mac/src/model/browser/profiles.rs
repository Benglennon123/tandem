//! Which profile each space and tab loads in. See [`crate::model::profile`].
//!
//! A tab loads in its space's profile. Essentials belong to the window, so they
//! load in Default whichever space shows them. A page made in one profile cannot
//! move to another: when a tab's profile changes, because it moved space or its
//! space switched profile, [`Browser::stale_views`] names it so the chrome drops
//! its page and loads it again in the new profile.

use tandem_core::{SessionId, TabId};

use super::super::profile::Profiles;
use super::{Browser, SpaceId};
use crate::UiMacError;

impl Browser {
    /// The window's named profiles.
    #[must_use]
    pub fn profiles(&self) -> &Profiles {
        &self.profiles
    }

    /// Makes a named profile, or finds the one with this name. `None` for a name
    /// that means Default. See [`Profiles::add`].
    pub fn add_profile(&mut self, name: &str) -> Option<SessionId> {
        let session = self.profiles.add(name)?;
        tracing::info!(%session, "profile added");
        Some(session)
    }

    /// Adds a profile with a known session, as a saved session restores it.
    pub(crate) fn restore_profile(&mut self, session: SessionId, name: &str) {
        self.profiles.insert(session, name);
    }

    /// Makes a space and shows it, like [`Browser::new_space`], in a profile.
    /// An unknown profile falls back to Default.
    pub fn new_space_in(&mut self, name: &str, profile: Option<SessionId>) -> SpaceId {
        let id = self.new_space(name);
        let _ = self.set_space_profile(id, profile);
        id
    }

    /// Sets the profile a space's tabs load in. Returns true when it changed.
    /// An unknown profile changes nothing.
    pub fn set_space_profile(
        &mut self,
        space: SpaceId,
        profile: Option<SessionId>,
    ) -> Result<bool, UiMacError> {
        let index = self.space_index(space)?;
        if !self.profiles.contains(profile) || self.spaces[index].profile == profile {
            return Ok(false);
        }
        self.spaces[index].profile = profile;
        tracing::info!(
            ?space,
            profile = self.profiles.name_of(profile),
            "space profile set"
        );
        Ok(true)
    }

    /// Loads a space in the profile at `index` of [`Profiles::choices`]. One
    /// past the end makes a new profile named after the space, or "Profile N"
    /// when that name is taken by Default. Returns true when the profile changed.
    pub fn pick_profile(&mut self, space: SpaceId, index: usize) -> Result<bool, UiMacError> {
        let choices: Vec<Option<SessionId>> = self
            .profiles
            .choices()
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        let profile = match choices.get(index) {
            Some(profile) => *profile,
            None if index == choices.len() => {
                let name = self
                    .space(space)
                    .ok_or(UiMacError::UnknownSpace(space))?
                    .name
                    .clone();
                self.add_profile(&name).or_else(|| self.add_profile(""))
            }
            None => return Ok(false),
        };
        self.set_space_profile(space, profile)
    }

    /// The profile a tab loads in: its space's, or Default for Essentials and
    /// tabs this browser does not hold.
    #[must_use]
    pub fn profile_of(&self, tab: TabId) -> Option<SessionId> {
        if self.essentials.contains(&tab) {
            return None;
        }
        self.spaces
            .iter()
            .find(|s| s.position(tab).is_some())
            .and_then(|s| s.profile)
    }

    /// The session a tab's page uses: its profile's, or `default` for Default.
    #[must_use]
    pub fn session_of(&self, tab: TabId, default: SessionId) -> SessionId {
        self.profile_of(tab).unwrap_or(default)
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
    use super::*;

    #[test]
    fn spaces_start_in_default_and_take_known_profiles_only() {
        let mut b = Browser::default();
        let home = b.active_space().id();
        assert_eq!(b.active_space().profile(), None);
        assert_eq!(b.set_space_profile(home, Some(SessionId::new())), Ok(false));
        let work = b.add_profile("Work").unwrap();
        assert_eq!(b.set_space_profile(home, Some(work)), Ok(true));
        assert_eq!(b.set_space_profile(home, Some(work)), Ok(false));
        assert_eq!(b.active_space().profile(), Some(work));
        assert_eq!(b.set_space_profile(home, None), Ok(true));
    }

    #[test]
    fn tabs_resolve_to_their_space_session() {
        let mut b = Browser::default();
        let work = b.add_profile("Work").unwrap();
        let home_tab = b.open_tab("https://home.test/", "");
        let space = b.new_space_in("Work", Some(work));
        let work_tab = b.open_tab("https://work.test/", "");
        let default = SessionId::new();
        assert_eq!(b.space(space).unwrap().profile(), Some(work));
        assert_eq!(b.session_of(home_tab, default), default);
        assert_eq!(b.session_of(work_tab, default), work);
        assert_eq!(b.session_of(TabId::new(), default), default);
    }

    #[test]
    fn picking_past_the_end_makes_a_profile_named_after_the_space() {
        let mut b = Browser::new("Work");
        let space = b.active_space().id();
        assert_eq!(b.pick_profile(space, 1), Ok(true));
        let work = b.active_space().profile().unwrap();
        assert_eq!(b.profiles().name_of(Some(work)), "Work");
        assert_eq!(b.pick_profile(space, 0), Ok(true));
        assert_eq!(b.active_space().profile(), None);
        assert_eq!(b.pick_profile(space, 1), Ok(true));
        assert_eq!(b.active_space().profile(), Some(work));
        assert_eq!(b.pick_profile(space, 9), Ok(false));

        let default = b.new_space("Default");
        assert_eq!(b.pick_profile(default, 2), Ok(true));
        let named = b.space(default).unwrap().profile();
        assert_eq!(b.profiles().name_of(named), "Profile 2");
    }

    #[test]
    fn essentials_always_use_default() {
        let mut b = Browser::default();
        let work = b.add_profile("Work").unwrap();
        let home = b.active_space().id();
        b.set_space_profile(home, Some(work)).unwrap();
        let tab = b.open_tab("https://mail.test/", "");
        assert_eq!(b.profile_of(tab), Some(work));
        b.add_essential(tab, 0).unwrap();
        assert_eq!(b.profile_of(tab), None);
    }

    #[test]
    fn moving_or_switching_profile_makes_views_stale() {
        let mut b = Browser::default();
        let work = b.add_profile("Work").unwrap();
        let a = b.open_tab("https://a.test/", "");
        let c = b.open_tab("https://c.test/", "");
        let gone = TabId::new();
        let views = || [(a, None), (c, None), (gone, None)];
        assert!(b.stale_views(views()).is_empty());

        let space = b.add_space("Work");
        b.set_space_profile(space, Some(work)).unwrap();
        b.move_to_space(a, space).unwrap();
        assert_eq!(b.stale_views(views()), vec![a]);

        let home = b.spaces()[0].id();
        b.set_space_profile(home, Some(work)).unwrap();
        assert_eq!(b.stale_views(views()), vec![a, c]);
        assert!(b.stale_views([(a, Some(work)), (c, Some(work))]).is_empty());
    }
}
