//! The tandem account in the chrome, as plain data: whether it is on and who is signed
//! in. The app sets it at launch and after each sign-in or sign-out. See ADR 0063.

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

/// Sets where the account stands.
pub fn set_state(state: AccountState) {
    let n = match state {
        AccountState::Off => 0,
        AccountState::SignedOut => 1,
        AccountState::SignedIn => 2,
    };
    STATE.store(n, Ordering::Relaxed);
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
