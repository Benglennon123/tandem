//! Profiles: separate logins for different spaces in one window.
//!
//! Every space belongs to a profile. The Default profile is the browser's own
//! session, the one every space used before profiles existed. Named profiles,
//! such as Work or Personal, each have their own [`SessionId`]: their own cookie
//! jar and their own Chromium request context, kept on disk under that ID.
//!
//! A space and its profile are one thing to the human: every new space gets a
//! fresh profile named after it, and renaming the space renames the profile.
//! The first space of a new browser uses Default. A space names its profile by
//! session, or by nothing for Default. Each profile has its own Essentials,
//! which load in that profile.

use tandem_core::SessionId;

/// Name of the browser's own profile, which no named profile may take.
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
/// in the list: it always exists, and the first space uses it.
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

    /// Makes a new profile for a new space, always a fresh one. Its name is
    /// `name`, or `name 2`, `name 3` and on when that is taken or means Default.
    pub fn add_fresh(&mut self, name: &str) -> SessionId {
        let name = self.free_name(name, None);
        self.insert(SessionId::new(), name)
    }

    /// Renames a profile, as renaming its space does. A taken name gets a
    /// number, as in [`Profiles::add_fresh`]. Returns false for an unknown one.
    pub fn rename(&mut self, session: SessionId, name: &str) -> bool {
        let name = self.free_name(name, Some(session));
        match self.list.iter_mut().find(|p| p.session == session) {
            Some(profile) => {
                profile.name = name;
                true
            }
            None => false,
        }
    }

    /// `name` trimmed, or with the first free number after it when another
    /// profile than `own` has it, or it means Default.
    fn free_name(&self, name: &str, own: Option<SessionId>) -> String {
        let base = match name.trim() {
            "" => "Profile",
            n => n,
        };
        let taken = |n: &str| {
            n.eq_ignore_ascii_case(DEFAULT_PROFILE)
                || self
                    .list
                    .iter()
                    .any(|p| Some(p.session) != own && p.name.eq_ignore_ascii_case(n))
        };
        if !taken(base) {
            return base.to_owned();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !taken(n))
            .unwrap_or_else(|| base.to_owned())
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
    fn fresh_profiles_never_share_a_name_or_a_session() {
        let mut profiles = Profiles::default();
        let work = profiles.add_fresh(" Work ");
        let again = profiles.add_fresh("work");
        assert_ne!(work, again);
        assert_eq!(profiles.get(work).unwrap().name(), "Work");
        assert_eq!(profiles.get(again).unwrap().name(), "work 2");
        let default = profiles.add_fresh("Default");
        assert_eq!(profiles.get(default).unwrap().name(), "Default 2");
        assert!(profiles.rename(again, "Side"));
        assert_eq!(profiles.get(again).unwrap().name(), "Side");
        assert!(profiles.rename(again, "Side"), "its own name is free");
        assert_eq!(profiles.get(again).unwrap().name(), "Side");
        assert!(!profiles.rename(SessionId::new(), "Gone"));
    }

    #[test]
    fn only_default_and_listed_profiles_are_known() {
        let profiles = Profiles::default();
        assert!(profiles.contains(None));
        assert!(!profiles.contains(Some(SessionId::new())));
    }

    #[test]
    fn insert_keeps_the_session_it_is_given() {
        let mut profiles = Profiles::default();
        let session = SessionId::new();
        assert_eq!(profiles.insert(session, "Work"), session);
        profiles.insert(session, "Renamed");
        assert_eq!(profiles.get(session).unwrap().name(), "Work");
    }
}
