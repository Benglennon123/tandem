//! What tandem may use on this Mac, and asking macOS for it ahead of time.
//!
//! Sites reach the camera, the microphone, location, Bluetooth security keys and
//! the screen through tandem, so macOS asks the human about tandem first. Asked
//! one at a time, the questions land in the middle of a call or a sign-in. The
//! welcome asks for them together instead, and Settings shows where each stands.
//! A site still needs the human's own yes before it uses any of them.
//!
//! - [`Access`] and [`State`] are plain data with their words, on every platform.
//! - `system` (macOS only) reads each one's state and asks for it.

#![cfg_attr(target_os = "macos", allow(unsafe_code))] // Framework calls in `system`.

#[cfg(target_os = "macos")]
mod system;

#[cfg(target_os = "macos")]
pub use system::{ask, check};

/// Something tandem asks macOS for, in the order the welcome asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Access {
    /// Posting notifications for sites.
    Notifications,
    /// Signing in with the passkeys in iCloud Keychain.
    Passkeys,
    /// Reaching a security key or a phone nearby, to sign in.
    Bluetooth,
    /// The camera, for video calls.
    Camera,
    /// The microphone, for calls and voice.
    Microphone,
    /// The Mac's location, for maps and local results.
    Location,
    /// Sharing the screen or a window in a call.
    ScreenRecording,
}

impl Access {
    /// Every one, in the order the welcome asks. Screen recording comes last
    /// because macOS sends the human to System Settings for it.
    pub const ALL: [Self; 7] = [
        Self::Notifications,
        Self::Passkeys,
        Self::Bluetooth,
        Self::Camera,
        Self::Microphone,
        Self::Location,
        Self::ScreenRecording,
    ];

    /// Its name on its row.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Notifications => "Notifications",
            Self::Passkeys => "Passkeys",
            Self::Bluetooth => "Bluetooth",
            Self::Camera => "Camera",
            Self::Microphone => "Microphone",
            Self::Location => "Location",
            Self::ScreenRecording => "Screen recording",
        }
    }

    /// The quiet line under its name: what it is for.
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::Notifications => "Sites you allow can tell you when something happens.",
            Self::Passkeys => "Sign in with the passkeys in your iCloud Keychain.",
            Self::Bluetooth => "Sign in with a security key or a phone nearby.",
            Self::Camera => "Sites you allow can use it for video calls.",
            Self::Microphone => "Sites you allow can use it for calls and voice.",
            Self::Location => "Sites you allow can show what is near you.",
            Self::ScreenRecording => "Share your screen or a window in a call.",
        }
    }

    /// The System Settings pane where the human can change it.
    #[must_use]
    pub fn settings_url(self) -> &'static str {
        match self {
            Self::Notifications => "x-apple.systempreferences:com.apple.preference.notifications",
            Self::Passkeys => "x-apple.systempreferences:com.apple.preference.security?Privacy",
            Self::Bluetooth => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth"
            }
            Self::Camera => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera"
            }
            Self::Microphone => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
            }
            Self::Location => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices"
            }
            Self::ScreenRecording => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
        }
    }
}

/// Where one [`Access`] stands with macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// macOS has not asked yet. Asking shows its prompt.
    NotAsked,
    /// tandem may use it.
    Allowed,
    /// The human said no, or a profile blocks it. Only System Settings can change it.
    Denied,
    /// This build cannot ask, such as when it runs outside the app bundle.
    Unavailable,
}

impl State {
    /// The word shown where there is no button.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::NotAsked => "Not asked yet",
            Self::Allowed => "Allowed",
            Self::Denied => "Off in System Settings",
            Self::Unavailable => "Not in this build",
        }
    }

    /// True when asking would show a prompt.
    #[must_use]
    pub fn can_ask(self) -> bool {
        self == Self::NotAsked
    }
}

/// The ones in `states` still to ask, in asking order.
#[must_use]
pub fn to_ask(states: &[(Access, State)]) -> Vec<Access> {
    Access::ALL
        .into_iter()
        .filter(|a| states.iter().any(|(b, s)| a == b && s.can_ask()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_calm_and_short() {
        for access in Access::ALL {
            for line in [access.name(), access.reason()] {
                assert!(!line.contains('!'), "{line}");
                assert!(
                    line.chars().next().is_some_and(char::is_uppercase),
                    "{line}"
                );
                assert!(line.len() <= 60, "{line}");
            }
        }
        for state in [
            State::NotAsked,
            State::Allowed,
            State::Denied,
            State::Unavailable,
        ] {
            assert!(!state.label().contains('!'));
        }
    }

    #[test]
    fn every_one_opens_system_settings() {
        for access in Access::ALL {
            assert!(
                access
                    .settings_url()
                    .starts_with("x-apple.systempreferences:"),
                "{access:?}"
            );
        }
    }

    #[test]
    fn screen_recording_is_asked_last() {
        assert_eq!(Access::ALL.last(), Some(&Access::ScreenRecording));
    }

    #[test]
    fn only_unasked_ones_are_asked_in_order() {
        let states = [
            (Access::Location, State::NotAsked),
            (Access::Camera, State::Allowed),
            (Access::Notifications, State::NotAsked),
            (Access::Microphone, State::Denied),
            (Access::Passkeys, State::Unavailable),
        ];
        assert_eq!(to_ask(&states), [Access::Notifications, Access::Location]);
        assert!(to_ask(&[]).is_empty());
    }
}
