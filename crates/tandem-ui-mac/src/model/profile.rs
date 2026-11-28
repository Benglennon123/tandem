//! Profiles: separate logins for different spaces in one window.
//!
//! Every space belongs to a profile. The Default profile is the browser's own
//! session, the one every space used before profiles existed. Named profiles,
//! such as Work or Personal, each have their own [`SessionId`]: their own cookie
//! jar and their own Chromium request context, kept on disk under that ID.
//!
//! A space names its profile by session, or by nothing for Default. Essentials
//! belong to the window, so they always use Default.

use tandem_core::SessionId;

/// Name the human sees for the browser's own profile.
pub const DEFAULT_PROFILE: &str = "Default";

/// One named profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    session: SessionId,
    name: String,
}

impl Profile {
    /// The session this profile's pages load in. Stable across launches.
    #[must_use]
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// Display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// The window's named profiles, in the order they were made. Default is not
/// in the list: it always exists and always comes first in menus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profiles {
    list: Vec<Profile>,
}

impl Profiles {
    /// Named profiles in order. Default is not included.
    #[must_use]
    pub fn list(&self) -> &[Profile] {
        &self.list
    }

    /// A named profile by session.
    #[must_use]
    pub fn get(&self, session: SessionId) -> Option<&Profile> {
        self.list.iter().find(|p| p.session == session)
    }

    /// True when `profile` is Default or a profile in the list.
    #[must_use]
    pub fn contains(&self, profile: Option<SessionId>) -> bool {
        profile.is_none_or(|s| self.get(s).is_some())
    }

    /// Display name of a space's profile. Unknown sessions read as Default.
    #[must_use]
    pub fn name_of(&self, profile: Option<SessionId>) -> &str {
        profile
            .and_then(|s| self.get(s))
            .map_or(DEFAULT_PROFILE, Profile::name)
    }

    /// Every profile a space can use, Default first, as (profile, name).
    #[must_use]
    pub fn choices(&self) -> Vec<(Option<SessionId>, &str)> {
        std::iter::once((None, DEFAULT_PROFILE))
            .chain(self.list.iter().map(|p| (Some(p.session), p.name())))
            .collect()
    }

    /// Makes a named profile and returns its session. A blank name becomes
    /// "Profile N". A name already taken, ignoring case, returns that profile
    /// instead of making a second one. "Default" names the Default profile.
    pub fn add(&mut self, name: &str) -> Option<SessionId> {
        let name = match name.trim() {
            "" => format!("Profile {}", self.list.len() + 1),
            n => n.to_owned(),
        };
        if name.eq_ignore_ascii_case(DEFAULT_PROFILE) {
            return None;
        }
        if let Some(existing) = self
            .list
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&name))
        {
            return Some(existing.session);
        }
        Some(self.insert(SessionId::new(), name))
    }

    /// Adds a profile with a known session, as a saved session restores it.
    /// A session already listed keeps its first name.
    pub fn insert(&mut self, session: SessionId, name: impl Into<String>) -> SessionId {
        if self.get(session).is_none() {
            self.list.push(Profile {
                session,
                name: name.into(),
            });
        }
        session
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_comes_first_and_is_not_listed() {
        let mut profiles = Profiles::default();
        let work = profiles.add("Work").unwrap();
        let choices = profiles.choices();
        assert_eq!(choices[0], (None, DEFAULT_PROFILE));
        assert_eq!(choices[1], (Some(work), "Work"));
        assert_eq!(profiles.list().len(), 1);
    }

    #[test]
    fn names_are_trimmed_unique_and_never_default() {
        let mut profiles = Profiles::default();
        let work = profiles.add("  Work ").unwrap();
        assert_eq!(profiles.add("work"), Some(work));
        assert_eq!(profiles.add("default"), None);
        let blank = profiles.add("   ").unwrap();
        assert_eq!(profiles.name_of(Some(blank)), "Profile 2");
        assert_eq!(profiles.list().len(), 2);
    }

    #[test]
    fn unknown_sessions_read_as_default() {
        let profiles = Profiles::default();
        assert_eq!(profiles.name_of(Some(SessionId::new())), DEFAULT_PROFILE);
        assert!(profiles.contains(None));
        assert!(!profiles.contains(Some(SessionId::new())));
    }

    #[test]
    fn insert_keeps_the_session_it_is_given() {
        let mut profiles = Profiles::default();
        let session = SessionId::new();
        assert_eq!(profiles.insert(session, "Work"), session);
        profiles.insert(session, "Renamed");
        assert_eq!(profiles.name_of(Some(session)), "Work");
    }
}
