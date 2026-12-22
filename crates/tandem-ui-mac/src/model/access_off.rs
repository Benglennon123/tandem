//! What a tab says when macOS keeps something a site needs from tandem.
//!
//! The human allowed the site, but said no to tandem in the macOS prompt, or turned
//! it off in System Settings. macOS never asks twice, so without a word the camera
//! just stays dark. [`tells`] says when to speak up, [`notice`] holds the copy, and
//! [`AccessNotices`] keeps it to one card for each thing on each site.

use std::collections::HashMap;

use tandem_access::{Access, State};
use tandem_core::TabId;

use crate::model::nearby_sign_in;
use crate::model::permissions::OPEN_SETTINGS;
use crate::model::site_notices::{NoticeCopy, Notices};

/// Whether to tell the human `access` is off. It stood at `before` when the site
/// needed it, and at `after` once macOS had its chance to ask.
///
/// A no given just now is not told back, only a no from before. Location is the
/// exception: Chromium remembers the site may have it and from then on blocks it
/// without asking tandem, so there is no later try to speak up on.
#[must_use]
pub fn tells(access: Access, before: State, after: State) -> bool {
    after == State::Denied && (before == State::Denied || access == Access::Location)
}

/// The card for what is `off` when `site` needs it. Its accept button opens the pane
/// of the first one in System Settings.
#[must_use]
pub fn notice(off: &[Access], site: &str) -> NoticeCopy {
    let has = |access| off.contains(&access);
    let (title, message) = match (has(Access::Camera), has(Access::Microphone)) {
        (true, true) => (
            "Camera and microphone are off for tandem",
            format!("To use them on {site}, turn on both for tandem in System Settings."),
        ),
        (true, false) => (
            "Camera is off for tandem",
            format!("To use it on {site}, turn on the camera for tandem in System Settings."),
        ),
        (false, true) => (
            "Microphone is off for tandem",
            format!("To use it on {site}, turn on the microphone for tandem in System Settings."),
        ),
        (false, false) if has(Access::Location) => (
            "Location is off for tandem",
            format!("To share it with {site}, turn on location for tandem in System Settings."),
        ),
        (false, false) => return nearby_sign_in::notice(),
    };
    NoticeCopy {
        title: title.to_owned(),
        message: format!("{message} Then try again."),
        accept: OPEN_SETTINGS,
        decline: Some("Dismiss"),
    }
}

/// When to show the card: one at a time in a tab, and not again for the same thing
/// on the same site once dismissed. Lasts until tandem quits.
#[derive(Debug, Default)]
pub struct AccessNotices(HashMap<Access, Notices>);

impl AccessNotices {
    /// `site`, in `tab`, needs what is `off`. Returns true when the card should show
    /// now, and records it as open.
    pub fn due(&mut self, tab: TabId, site: &str, off: &[Access]) -> bool {
        if self.0.values().any(|n| n.is_open(tab)) {
            return false;
        }
        let mut due = false;
        for access in off {
            due |= self.0.entry(*access).or_default().due(tab, site);
        }
        due
    }

    /// The human dismissed the card in `tab`. It stays quiet from now on.
    pub fn dismissed(&mut self, tab: TabId) {
        self.0.values_mut().for_each(|n| n.closed(tab));
    }

    /// A new document loaded in `tab`. Returns true when its card should go, because
    /// the page moved to another site.
    pub fn page_loaded(&mut self, tab: TabId, site: Option<&str>) -> bool {
        let mut left = false;
        for notices in self.0.values_mut() {
            left |= notices.page_loaded(tab, site);
        }
        left
    }

    /// The card in `tab` went away without a no: the tab closed, or the human went to
    /// System Settings. If it is still off next time, the card may show again.
    pub fn forget(&mut self, tab: TabId) {
        self.0.values_mut().for_each(|n| n.forget(tab));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEET: &str = "meet.google.com";
    const BOTH: [Access; 2] = [Access::Camera, Access::Microphone];

    #[test]
    fn only_an_earlier_no_is_told() {
        for access in BOTH {
            assert!(tells(access, State::Denied, State::Denied));
            assert!(!tells(access, State::NotAsked, State::Denied));
            assert!(!tells(access, State::NotAsked, State::Allowed));
            assert!(!tells(access, State::Unavailable, State::Unavailable));
        }
    }

    #[test]
    fn location_is_told_at_once() {
        assert!(tells(Access::Location, State::NotAsked, State::Denied));
        assert!(!tells(Access::Location, State::NotAsked, State::Allowed));
    }

    #[test]
    fn copy_is_calm_and_names_what_is_off() {
        for (off, word) in [
            (&BOTH[..], "Camera and microphone"),
            (&BOTH[..1], "Camera"),
            (&BOTH[1..], "Microphone"),
            (&[Access::Location][..], "Location"),
            (&[Access::Bluetooth][..], "Bluetooth"),
        ] {
            let copy = notice(off, MEET);
            let text = format!("{} {}", copy.title, copy.message);
            assert!(copy.title.starts_with(word), "{}", copy.title);
            assert!(copy.title.len() <= 40, "{}", copy.title);
            assert!(!text.contains('!'));
            assert!(!text.contains('\u{2014}'), "no em dashes");
            assert!(text.ends_with("Then try again."), "{text}");
            assert_eq!(copy.accept, OPEN_SETTINGS);
        }
        assert!(notice(&BOTH, MEET).message.contains(MEET));
    }

    #[test]
    fn dismissing_quiets_that_thing_on_that_site() {
        let mut n = AccessNotices::default();
        let tab = TabId::new();
        assert!(n.due(tab, MEET, &BOTH[..1]));
        assert!(!n.due(tab, MEET, &BOTH), "one card at a time");
        n.dismissed(tab);
        assert!(!n.due(tab, MEET, &BOTH[..1]));
        assert!(n.due(tab, MEET, &BOTH[1..]), "the microphone is news");
        n.dismissed(tab);
        assert!(!n.due(tab, MEET, &BOTH));
        assert!(n.due(tab, "zoom.us", &BOTH), "other sites still say so");
    }

    #[test]
    fn opening_settings_leaves_the_rest_to_say() {
        let mut n = AccessNotices::default();
        let tab = TabId::new();
        assert!(n.due(tab, MEET, &BOTH));
        n.forget(tab);
        // The camera is on now. The microphone has a pane of its own.
        assert!(n.due(tab, MEET, &BOTH[1..]));
    }

    #[test]
    fn leaving_the_site_closes_the_card() {
        let mut n = AccessNotices::default();
        let tab = TabId::new();
        assert!(n.due(tab, MEET, &BOTH));
        assert!(!n.page_loaded(tab, Some(MEET)));
        assert!(n.page_loaded(tab, Some("example.com")));
        assert!(n.due(tab, MEET, &BOTH));
    }
}
