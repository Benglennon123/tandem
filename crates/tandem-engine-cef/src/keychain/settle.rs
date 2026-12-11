//! Adds the copy of Chromium's key that is missing, once Chromium has the key.
//!
//! [`super::copies`] decides. This reads both copies, adds the one it says, and logs
//! what happened. It never updates or deletes an item.

use objc2_security::errSecDuplicateItem;

use super::copies::{self, Copy, Step, Where};
use super::lookup::{self, Value};

/// Reads both copies and adds the missing one. May block on macOS's keychain service,
/// so run it off the main thread.
pub(super) fn settle() {
    let this_mac = lookup::find(Where::ThisMac);
    let icloud = lookup::find(Where::ICloud);
    let step = copies::step(&this_mac, &icloud);
    match step {
        Step::Nothing
            if [&this_mac, &icloud]
                .iter()
                .any(|c| matches!(c, Copy::Unreadable(_))) =>
        {
            tracing::warn!(
                this_mac = state(&this_mac),
                icloud = state(&icloud),
                "could not read a copy of chromium's key; a later launch tries again"
            );
        }
        Step::Nothing => tracing::info!(
            this_mac = state(&this_mac),
            icloud = state(&icloud),
            "chromium's key copies as they should be"
        ),
        Step::Differ => {
            tracing::info!("another mac's key is in icloud keychain; this mac keeps its own")
        }
        Step::Add(at) => {
            if let Some(value) = copies::source(at, &this_mac, &icloud) {
                add(at, value);
            }
        }
    }
}

/// Adds the copy `at` one place and checks it reads back.
fn add(at: Where, value: &Value) {
    let status = lookup::add(at, value);
    #[allow(non_upper_case_globals)]
    match status {
        0 => {
            let same = matches!(lookup::find(at), Copy::Held(read) if read == *value);
            tracing::info!(?at, same, "copied chromium's key");
        }
        // It arrived, or another launch added it, since the look a moment ago.
        errSecDuplicateItem => tracing::info!(?at, "chromium's key copy already there"),
        // Nothing is lost: the other copy is still there. A later launch tries again.
        status => tracing::warn!(?at, status, "could not copy chromium's key"),
    }
}

/// A copy's state for the log, never its value.
fn state<V>(copy: &Copy<V>) -> &'static str {
    match copy {
        Copy::Missing => "missing",
        Copy::Held(_) => "held",
        Copy::Unreadable(_) => "unreadable",
    }
}
