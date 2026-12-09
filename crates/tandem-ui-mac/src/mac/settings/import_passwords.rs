//! The saved passwords part of a browser's import. See ADR 0073.
//!
//! It runs after the browser's bookmarks and history, on its own thread: it decrypts
//! the saved passwords and hands them to the app's hook, which adds them to tandem's
//! password store. For Chrome, Arc and Brave that reads the browser's key from the
//! Keychain, which shows the macOS prompt for the Mac's password. Zen and Firefox
//! keep their key in the profile, so no prompt shows, and a profile with a primary
//! password is not read. No password is kept here, logged or written anywhere else.
//!
//! What the row says is here too. The views are `import`'s.

use std::path::Path;

use tandem_import::{ImportError, Keychain, Source};

use super::{PasswordsHook, count, plural};

/// Where one browser's passwords stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Passwords {
    /// Not imported yet.
    Ready,
    /// Running now.
    Running,
    /// Finished: how many came across, how many tandem already had, and how many
    /// could not be read or stored.
    Done {
        added: usize,
        skipped: usize,
        lost: usize,
    },
    /// The browser has no saved passwords.
    Empty,
    /// The human did not allow the Keychain prompt.
    Denied,
    /// A Zen or Firefox profile with a primary password, which tandem does not ask for.
    PrimaryPassword,
    /// macOS blocked the files.
    Blocked,
    /// Something went wrong.
    Failed,
}

impl Passwords {
    /// What an earlier import left.
    pub(super) fn initial(imported: Option<usize>) -> Self {
        match imported {
            None => Self::Ready,
            Some(0) => Self::Empty,
            Some(added) => Self::Done {
                added,
                skipped: 0,
                lost: 0,
            },
        }
    }

    /// What the row adds about passwords, or `None` before they were asked for.
    pub(super) fn line(&self, source: Source) -> Option<String> {
        Some(match self {
            Self::Ready => return None,
            Self::Running if tandem_import::passwords_need_keychain(source) => {
                "For passwords, macOS asks for your Mac's password. Choose Allow.".to_owned()
            }
            Self::Running => "Adding passwords.".to_owned(),
            Self::Done {
                added,
                skipped,
                lost,
            } => {
                let mut s = format!("Added {}.", plural(*added, "password", "passwords"));
                if *skipped > 0 {
                    s.push_str(&format!(" {} already here.", count(*skipped)));
                }
                if *lost > 0 {
                    s.push_str(&format!(" {} couldn't be added.", count(*lost)));
                }
                s
            }
            Self::Empty => "No saved passwords.".to_owned(),
            Self::Denied => "Passwords weren't allowed. Try again and choose Allow.".to_owned(),
            Self::PrimaryPassword => format!(
                "{} has a primary password, so tandem can't read its passwords yet.",
                source.name()
            ),
            Self::Blocked => "macOS blocked the passwords.".to_owned(),
            Self::Failed => "Couldn't add passwords.".to_owned(),
        })
    }

    /// Whether an import would read them now.
    pub(super) fn can_start(&self) -> bool {
        !matches!(self, Self::Running | Self::Done { .. } | Self::Empty)
    }

    /// The row's button once bookmarks and history are in and passwords are not.
    pub(super) fn button_title(&self) -> &'static str {
        match self {
            Self::Ready => "Add passwords",
            _ => "Try again",
        }
    }

    /// How many came across, to keep in the settings, once the import is finished.
    pub(super) fn imported(&self) -> Option<usize> {
        match self {
            Self::Done { added, .. } => Some(*added),
            Self::Empty => Some(0),
            _ => None,
        }
    }

    /// The state an import's outcome leaves: what was read and could not be, and what
    /// the store did with it.
    fn after(outcome: Result<(usize, usize), ImportError>, stored: Option<(usize, usize)>) -> Self {
        match (outcome, stored) {
            (Ok((0, 0)), _) => Self::Empty,
            // Nothing decrypted, so nothing went to the store.
            (Ok((0, unreadable)), _) => Self::Done {
                added: 0,
                skipped: 0,
                lost: unreadable,
            },
            (Ok((read, unreadable)), Some((added, skipped))) => Self::Done {
                added,
                skipped,
                lost: unreadable + read.saturating_sub(added + skipped),
            },
            (Ok(_), None) => Self::Failed,
            (Err(ImportError::KeychainDenied(_)), _) => Self::Denied,
            (Err(ImportError::PrimaryPassword(_)), _) => Self::PrimaryPassword,
            (Err(ImportError::NeedsFullDiskAccess(_)), _) => Self::Blocked,
            (Err(ImportError::KeychainMissing(_) | ImportError::NotFound(_)), _) => Self::Empty,
            (Err(_), _) => Self::Failed,
        }
    }
}

/// Reads `source`'s saved passwords and adds them through `hook`. Blocks, on the
/// Keychain prompt too, so it runs on the import's own thread.
pub(super) fn run(source: Source, home: &Path, hook: &PasswordsHook) -> Passwords {
    match tandem_import::read_passwords(source, home, &Keychain) {
        Ok(found) => {
            let counts = (found.passwords.len(), found.unreadable);
            let stored = if found.passwords.is_empty() {
                None
            } else {
                hook(found.passwords)
            };
            Passwords::after(Ok(counts), stored)
        }
        Err(error) => {
            tracing::warn!(browser = source.key(), %error, "password import failed");
            Passwords::after(Err(error), None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_say_what_happened() {
        let done = |added, skipped, lost| Passwords::Done {
            added,
            skipped,
            lost,
        };
        assert_eq!(
            Passwords::after(Ok((156, 2)), Some((150, 6))),
            done(150, 6, 2)
        );
        // The store took 150 of 156 and held none of the rest.
        assert_eq!(
            Passwords::after(Ok((156, 2)), Some((150, 0))),
            done(150, 0, 8)
        );
        assert_eq!(Passwords::after(Ok((0, 0)), None), Passwords::Empty);
        assert_eq!(Passwords::after(Ok((5, 0)), None), Passwords::Failed);
        assert_eq!(Passwords::after(Ok((0, 7)), None), done(0, 0, 7));
        for (error, state) in [
            (
                ImportError::KeychainDenied(Source::Chrome),
                Passwords::Denied,
            ),
            (
                ImportError::KeychainMissing(Source::Brave),
                Passwords::Empty,
            ),
            (
                ImportError::PrimaryPassword(Source::Zen),
                Passwords::PrimaryPassword,
            ),
        ] {
            assert_eq!(Passwords::after(Err(error), None), state);
        }
    }

    #[test]
    fn lines_are_calm_and_name_the_count() {
        let some = Passwords::Done {
            added: 3400,
            skipped: 12,
            lost: 2,
        };
        assert_eq!(
            some.line(Source::Chrome).as_deref(),
            Some("Added 3,400 passwords. 12 already here. 2 couldn't be added.")
        );
        assert_eq!(Passwords::Ready.line(Source::Chrome), None);
        for state in [
            Passwords::Running,
            Passwords::Denied,
            Passwords::Empty,
            Passwords::PrimaryPassword,
            Passwords::Blocked,
            Passwords::Failed,
        ] {
            let line = state.line(Source::Zen).unwrap_or_default();
            assert!(line.ends_with('.') && !line.contains('!'));
        }
    }

    #[test]
    fn only_keychain_browsers_warn_of_the_macos_prompt() {
        let line = |source| Passwords::Running.line(source).unwrap_or_default();
        assert!(line(Source::Chrome).contains("Choose Allow"));
        assert!(!line(Source::Zen).contains("macOS"));
        assert!(!line(Source::Firefox).contains("macOS"));
    }

    #[test]
    fn finished_passwords_are_kept_and_failures_can_try_again() {
        for state in [Passwords::Denied, Passwords::Failed, Passwords::Blocked] {
            assert!(state.can_start());
            assert_eq!(state.imported(), None);
            assert_eq!(state.button_title(), "Try again");
        }
        assert_eq!(Passwords::Empty.imported(), Some(0));
        for kept in [None, Some(0), Some(7)] {
            let state = Passwords::initial(kept);
            assert_eq!(state.imported(), kept);
            assert_eq!(state.can_start(), kept.is_none());
        }
    }
}
