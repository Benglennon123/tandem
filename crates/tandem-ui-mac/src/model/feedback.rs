//! The Send feedback form: its copy and what each step of sending shows.
//!
//! Plain data. `tandem-telemetry`'s `feedback` module checks and sends the
//! message. The window lives in `mac::feedback`.

/// The window's title, and the menu item's and settings row's name.
pub const TITLE: &str = "Send feedback";
/// The menu item, which opens a window.
pub const MENU: &str = "Send feedback\u{2026}";
/// The settings row's button.
pub const SETTINGS_BUTTON: &str = "Write";
/// The settings row's hint.
pub const SETTINGS_HINT: &str = "Sent only when you press Send, even with usage off.";
/// Shown in the empty message box.
pub const MESSAGE_PLACEHOLDER: &str = "What's working, what isn't, what you'd like.";
/// Over the email field.
pub const EMAIL_LABEL: &str = "Email, optional";
/// Shown in the empty email field.
pub const EMAIL_PLACEHOLDER: &str = "If you'd like a reply";
/// Under the fields: what leaves the Mac.
pub const PRIVACY: &str = "Sent only when you press Send, with tandem's version and macOS. \
     Nothing from your pages or tabs.";
/// After sending.
pub const SENT: &str = "Thanks. We read every message.";
/// When sending failed.
pub const FAILED: &str = "Couldn't send it. Check your connection and try again.";
/// In a build with no way to send, such as a dev build.
pub const UNAVAILABLE: &str = "Feedback can't be sent from this build.";

/// Where the form is in sending one message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for the human to write and press Send.
    Writing,
    /// Sent, waiting for PostHog.
    Sending,
    /// PostHog took it.
    Sent,
    /// It did not go. The text stays so it can be sent again.
    Failed,
    /// This build cannot send feedback.
    Unavailable,
}

/// How the status line under the fields reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Quiet, in `ink-2`.
    Quiet,
    /// A problem, in `danger`.
    Problem,
}

impl Phase {
    /// The status line, if any.
    #[must_use]
    pub const fn status(self) -> Option<(&'static str, Tone)> {
        match self {
            Self::Writing => None,
            Self::Sending => Some(("Sending\u{2026}", Tone::Quiet)),
            Self::Sent => Some((SENT, Tone::Quiet)),
            Self::Failed => Some((FAILED, Tone::Problem)),
            Self::Unavailable => Some((UNAVAILABLE, Tone::Problem)),
        }
    }

    /// True while Send may be pressed.
    #[must_use]
    pub const fn can_send(self) -> bool {
        matches!(self, Self::Writing | Self::Failed)
    }

    /// True while the fields take typing.
    #[must_use]
    pub const fn editable(self) -> bool {
        matches!(self, Self::Writing | Self::Failed)
    }

    /// The button that closes the form.
    #[must_use]
    pub const fn close_title(self) -> &'static str {
        match self {
            Self::Sent | Self::Unavailable => "Done",
            _ => "Cancel",
        }
    }

    /// Where a form opened again starts. A sent message is not shown twice.
    #[must_use]
    pub const fn reopened(self, can_send: bool) -> Self {
        match (self, can_send) {
            (_, false) => Self::Unavailable,
            (Self::Sent | Self::Unavailable, true) => Self::Writing,
            (other, true) => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Phase; 5] = [
        Phase::Writing,
        Phase::Sending,
        Phase::Sent,
        Phase::Failed,
        Phase::Unavailable,
    ];

    #[test]
    fn copy_is_calm_and_sentence_case() {
        let mut lines = vec![
            TITLE,
            MENU,
            SETTINGS_BUTTON,
            SETTINGS_HINT,
            MESSAGE_PLACEHOLDER,
            EMAIL_LABEL,
            EMAIL_PLACEHOLDER,
            PRIVACY,
        ];
        lines.extend(ALL.iter().filter_map(|p| p.status().map(|s| s.0)));
        for line in lines {
            assert!(!line.contains('!'), "{line}");
            for sentence in line.split(". ") {
                let mut words = sentence.split(' ');
                let first = words.next().and_then(|w| w.chars().next());
                assert!(first.is_some_and(char::is_uppercase), "{line}");
                // The Send button is named as it reads.
                let caps = words
                    .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
                    .filter(|w| w.chars().next().is_some_and(char::is_uppercase))
                    .filter(|w| *w != "Send");
                assert_eq!(caps.count(), 0, "{line}");
            }
        }
    }

    #[test]
    fn send_only_while_writing_or_after_a_failure() {
        let can: Vec<Phase> = ALL.into_iter().filter(|p| p.can_send()).collect();
        assert_eq!(can, [Phase::Writing, Phase::Failed]);
    }

    #[test]
    fn a_failure_is_a_problem_and_success_is_quiet() {
        assert_eq!(Phase::Failed.status().map(|s| s.1), Some(Tone::Problem));
        assert_eq!(Phase::Sent.status(), Some((SENT, Tone::Quiet)));
        assert_eq!(Phase::Writing.status(), None);
    }

    #[test]
    fn a_build_that_cannot_send_says_so() {
        for p in ALL {
            assert_eq!(p.reopened(false), Phase::Unavailable);
        }
        assert_eq!(Phase::Unavailable.status().map(|s| s.0), Some(UNAVAILABLE));
        assert!(!Phase::Unavailable.can_send());
    }

    #[test]
    fn reopening_after_sending_starts_fresh() {
        assert_eq!(Phase::Sent.reopened(true), Phase::Writing);
        assert_eq!(Phase::Failed.reopened(true), Phase::Failed);
        assert_eq!(Phase::Sent.close_title(), "Done");
        assert_eq!(Phase::Writing.close_title(), "Cancel");
    }
}
