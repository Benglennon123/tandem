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
