//! The permissions list, shown in the welcome and in Settings: what each row
//! shows for where its [`Access`] stands, and the line above the list.
//!
//! macOS asks about each permission once. Asking them all here keeps the
//! questions out of the middle of a call or a sign-in.

use tandem_access::{Access, State};

/// The button that asks for everything not asked yet.
pub const ALLOW_ALL: &str = "Allow all";
/// The button on a row macOS has not asked about yet.
pub const ALLOW: &str = "Allow";
/// The button on a row that was turned off.
pub const OPEN_SETTINGS: &str = "Open Settings";

/// What sits on the right of one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowEnd {
    /// A button that shows macOS's prompt.
    Ask,
    /// A button that opens the row's pane in System Settings.
    OpenSettings,
    /// Quiet words, with no button.
    Note(&'static str),
}

impl RowEnd {
    /// What a row in `state` ends with.
    #[must_use]
    pub fn for_state(state: State) -> Self {
        match state {
            State::NotAsked => Self::Ask,
            State::Denied => Self::OpenSettings,
            State::Allowed | State::Unavailable => Self::Note(state.label()),
        }
    }

    /// The button's title, if it is a button.
    #[must_use]
    pub fn button(self) -> Option<&'static str> {
        match self {
            Self::Ask => Some(ALLOW),
            Self::OpenSettings => Some(OPEN_SETTINGS),
            Self::Note(_) => None,
        }
    }
}

/// The line beside Allow all, from where every row stands. Rows not read yet
/// are left out.
#[must_use]
pub fn summary(states: &[(Access, State)]) -> String {
    let left = tandem_access::to_ask(states).len();
    let off = states.iter().filter(|(_, s)| *s == State::Denied).count();
    match (left, off) {
        (0, 0) => "macOS has asked about everything.".to_owned(),
        (0, 1) => "One is off. You can turn it on in System Settings.".to_owned(),
        (0, n) => format!("{n} are off. You can turn them on in System Settings."),
        (1, _) => "macOS will ask about one more.".to_owned(),
        (n, _) => format!("macOS will ask about {n} more, one after another."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_ends_its_row_once() {
        assert_eq!(RowEnd::for_state(State::NotAsked).button(), Some(ALLOW));
        assert_eq!(
            RowEnd::for_state(State::Denied).button(),
            Some(OPEN_SETTINGS)
        );
        assert_eq!(RowEnd::for_state(State::Allowed), RowEnd::Note("Allowed"));
        assert_eq!(RowEnd::for_state(State::Unavailable).button(), None);
    }

    #[test]
    fn the_summary_counts_what_is_left() {
        let all: Vec<_> = Access::ALL.iter().map(|a| (*a, State::NotAsked)).collect();
        assert_eq!(
            summary(&all),
            "macOS will ask about 7 more, one after another."
        );
        let one = [
            (Access::Camera, State::NotAsked),
            (Access::Location, State::Allowed),
        ];
        assert_eq!(summary(&one), "macOS will ask about one more.");
        let off = [
            (Access::Camera, State::Denied),
            (Access::Location, State::Allowed),
        ];
        assert!(summary(&off).starts_with("One is off"));
        assert_eq!(summary(&[]), "macOS has asked about everything.");
    }

    #[test]
    fn copy_is_calm() {
        for line in [ALLOW_ALL, ALLOW, OPEN_SETTINGS] {
            assert!(!line.contains('!'));
        }
    }
}
