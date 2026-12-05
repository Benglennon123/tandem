//! What tandem does when a human tab starts a sign-in that may reach a phone or a
//! security key nearby.
//!
//! Both talk to the Mac over Bluetooth, and macOS lets tandem use it only once the
//! human allows it. Chromium does not ask, so a sign-in with a phone would wait on
//! "Connecting" with no word why. [`step`] says whether to ask macOS now, tell the
//! human it is off, or do nothing. [`notice`] holds the copy for the second.

use tandem_access::State;

use crate::model::permissions::OPEN_SETTINGS;
use crate::model::site_notices::NoticeCopy;

/// What to do about Bluetooth for one sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Ask macOS, which shows its prompt.
    Ask,
    /// Tell the human Bluetooth is off for tandem, with a way to turn it on.
    Tell,
    /// Nothing to do: it is allowed, or this build cannot ask.
    Nothing,
}

/// The step for a sign-in while Bluetooth stands at `state`. A no the human gives
/// in the prompt itself is not told back to them. Only a no from before is.
#[must_use]
pub fn step(state: State) -> Step {
    match state {
        State::NotAsked => Step::Ask,
        State::Denied => Step::Tell,
        State::Allowed | State::Unavailable => Step::Nothing,
    }
}

/// The card shown when Bluetooth is off. Its accept button opens the Bluetooth
/// pane of System Settings.
#[must_use]
pub fn notice() -> NoticeCopy {
    NoticeCopy {
        title: "Bluetooth is off for tandem".to_owned(),
        message: "To sign in with a phone or a security key nearby, turn on Bluetooth \
                  for tandem in System Settings. Then try again."
            .to_owned(),
        accept: OPEN_SETTINGS,
        decline: Some("Dismiss"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_once_then_tells() {
        assert_eq!(step(State::NotAsked), Step::Ask);
        assert_eq!(step(State::Denied), Step::Tell);
        assert_eq!(step(State::Allowed), Step::Nothing);
        assert_eq!(step(State::Unavailable), Step::Nothing);
    }

    #[test]
    fn copy_is_calm_and_short() {
        let copy = notice();
        let text = format!("{} {}", copy.title, copy.message);
        assert!(!text.contains('!'));
        assert!(!text.contains('\u{2014}'), "no em dashes");
        assert!(copy.title.len() <= 40, "{}", copy.title);
        assert!(text.contains("tandem"), "the wordmark stays lowercase");
        assert_eq!(copy.accept, OPEN_SETTINGS);
    }
}
