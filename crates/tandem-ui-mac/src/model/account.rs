//! The tandem account in the chrome, as plain data: whether it is on and who is signed
//! in. The app sets it at launch and after each sign-in or sign-out. See ADR 0063.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

/// Where the account stands, as the chrome shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountState {
    /// The account is off in this build or run.
    Off,
    /// The account is on and nobody is signed in.
    SignedOut,
    /// Someone is signed in.
    SignedIn,
}

static STATE: AtomicU8 = AtomicU8::new(0);
static EMAIL: Mutex<Option<String>> = Mutex::new(None);
static PROBLEM: Mutex<Option<Problem>> = Mutex::new(None);

/// Something that went wrong with the account, which the Account pane says until
/// the next sign-in, sign-out or restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// A sign-in could not reach the account service.
    SignInOffline,
    /// The human turned the sign-in down on the sign-in page.
    SignInCancelled,
    /// A sign-in failed some other way, such as an expired page.
    SignInFailed,
    /// A kept sign-in could not be restored for want of a network. tandem keeps trying.
    RestoreOffline,
    /// The Keychain would not keep, give back or forget the sign-in.
    Keychain,
}

impl Problem {
    /// What the Account pane says.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::SignInOffline => "Sign-in did not finish. Check your connection and try again.",
            Self::SignInCancelled => "Sign-in was cancelled.",
            Self::SignInFailed => "Sign-in did not finish. Try again.",
            Self::RestoreOffline => {
                "tandem could not reach your account. It will try again when you are online."
            }
            Self::Keychain => "tandem could not use the Keychain for your sign-in.",
        }
    }
}

/// Sets or clears what went wrong.
pub fn set_problem(problem: Option<Problem>) {
    *PROBLEM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = problem;
}

/// What went wrong last, if it still stands.
#[must_use]
pub fn problem() -> Option<Problem> {
    *PROBLEM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Someone signed in, with this email address.
pub fn set_signed_in(email: String) {
    *email_slot() = Some(email);
    STATE.store(2, Ordering::Relaxed);
}

/// The email address of whoever is signed in.
#[must_use]
pub fn email() -> Option<String> {
    if state() == AccountState::SignedIn {
        email_slot().clone()
    } else {
        None
    }
}

fn email_slot() -> std::sync::MutexGuard<'static, Option<String>> {
    EMAIL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Sets where the account stands. Use [`set_signed_in`] for someone signing in.
pub fn set_state(state: AccountState) {
    let n = match state {
        AccountState::Off => 0,
        AccountState::SignedOut => 1,
        AccountState::SignedIn => 2,
    };
    if state != AccountState::SignedIn {
        *email_slot() = None;
    }
    STATE.store(n, Ordering::Relaxed);
}

/// What the Account pane says about where the account stands.
#[must_use]
pub fn status_line(email: Option<&str>) -> String {
    match email {
        Some(email) => format!("Signed in as {email}."),
        None => "You are not signed in.".to_owned(),
    }
}

/// Where the account stands.
#[must_use]
pub fn state() -> AccountState {
    match STATE.load(Ordering::Relaxed) {
        1 => AccountState::SignedOut,
        2 => AccountState::SignedIn,
        _ => AccountState::Off,
    }
}

/// What a click on the shelf's account button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountClick {
    /// Start a sign-in.
    SignIn,
    /// Open settings on the Account pane.
    ShowAccount,
}

/// The account button at the bottom right of the sidebar's tool shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfButton {
    /// The SF Symbol it shows: a head and shoulders in a circle, outlined while
    /// signed out and filled while signed in. Both stay ink.
    pub symbol: &'static str,
    /// Its tooltip, which says who is signed in.
    pub tip: String,
    /// What a click does.
    pub click: AccountClick,
}

/// The shelf's account button for where the account stands, or `None` while the
/// account is off. It shows a glyph, not initials: at a toolbar button's size two
/// letters guessed from an email address read worse than a head.
#[must_use]
pub fn shelf_button(state: AccountState, email: Option<&str>) -> Option<ShelfButton> {
    match state {
        AccountState::Off => None,
        AccountState::SignedOut => Some(ShelfButton {
            symbol: "person.crop.circle",
            tip: "Sign in to tandem".to_owned(),
            click: AccountClick::SignIn,
        }),
        AccountState::SignedIn => Some(ShelfButton {
            symbol: "person.crop.circle.fill",
            tip: email.map_or_else(|| "Signed in".to_owned(), |e| format!("Signed in as {e}")),
            click: AccountClick::ShowAccount,
        }),
    }
}

/// True while the shelf has an account button.
#[must_use]
pub fn on() -> bool {
    state() != AccountState::Off
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_has_no_button() {
        assert_eq!(shelf_button(AccountState::Off, None), None);
    }

    #[test]
    fn signed_out_is_an_outline_that_signs_in() {
        let b = shelf_button(AccountState::SignedOut, None).unwrap();
        assert_eq!(b.symbol, "person.crop.circle");
        assert_eq!(b.click, AccountClick::SignIn);
        assert_eq!(b.tip, "Sign in to tandem");
    }

    #[test]
    fn signed_in_is_filled_and_names_who() {
        let b = shelf_button(AccountState::SignedIn, Some("ada@example.com")).unwrap();
        assert_eq!(b.symbol, "person.crop.circle.fill");
        assert_eq!(b.click, AccountClick::ShowAccount);
        assert_eq!(b.tip, "Signed in as ada@example.com");
        let unknown = shelf_button(AccountState::SignedIn, None).unwrap();
        assert_eq!(unknown.tip, "Signed in");
    }

    #[test]
    fn copy_is_calm() {
        for state in [AccountState::SignedOut, AccountState::SignedIn] {
            let b = shelf_button(state, Some("a@b.c")).unwrap();
            assert!(!b.tip.contains('!'));
        }
        for problem in [
            Problem::SignInOffline,
            Problem::SignInCancelled,
            Problem::SignInFailed,
            Problem::RestoreOffline,
            Problem::Keychain,
        ] {
            let m = problem.message();
            assert!(!m.contains('!'), "{m}");
            assert!(m.ends_with('.'), "{m}");
        }
    }

    #[test]
    fn a_problem_stands_until_cleared() {
        set_problem(Some(Problem::SignInOffline));
        assert_eq!(problem(), Some(Problem::SignInOffline));
        set_problem(None);
        assert_eq!(problem(), None);
    }
}
