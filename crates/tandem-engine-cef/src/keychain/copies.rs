//! Decides which copy of Chromium's key to add, so it reaches the human's other Macs.
//!
//! Each Mac keeps two copies of the key with the same value. Its own item, kept to this
//! Mac, is the one Chromium reads first. A synchronizable copy goes through iCloud
//! Keychain to the human's other Macs, so a new Mac has the key before its first
//! launch. Pure, so every case has a test. See ADR 0073, "The key in iCloud Keychain".
//!
//! | This Mac's | iCloud's | Step |
//! | --- | --- | --- |
//! | missing | missing | nothing: Chromium has not made a key |
//! | held | missing | copy it into iCloud |
//! | missing | held | keep it on this Mac: it came from another Mac |
//! | held | held, same value | nothing |
//! | held | held, another value | nothing: another Mac's key won in iCloud |
//! | either can't be read | | nothing, until a later launch |
//!
//! A step only ever adds. Nothing is updated or deleted, so no value can be lost. iCloud
//! keeps one of two synchronizable items with the same name and deletes the other on
//! every Mac. Because each Mac reads its own item first, that never costs a Mac its
//! sign-ins: it only decides which key a new Mac receives.

/// Where one copy of the key is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Where {
    /// Kept to this Mac, and read first.
    ThisMac,
    /// Synchronizable: iCloud Keychain carries it to the human's other Macs.
    ICloud,
}

/// What looking one copy up found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Copy<V> {
    /// macOS answered that there is no such item.
    Missing,
    /// The copy, with its value.
    Held(V),
    /// It could not be read, with macOS's status.
    Unreadable(i32),
}

/// What to do about the two copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Both are as they should be, or there is no key yet, or a copy can't be read.
    Nothing,
    /// Both are there with different values. This Mac keeps its own.
    Differ,
    /// Add a copy `at` this place, with the other copy's value.
    Add(Where),
}

/// What to do, given this Mac's copy and iCloud's.
pub(crate) fn step<V: PartialEq>(this_mac: &Copy<V>, icloud: &Copy<V>) -> Step {
    match (this_mac, icloud) {
        (Copy::Unreadable(_), _) | (_, Copy::Unreadable(_)) | (Copy::Missing, Copy::Missing) => {
            Step::Nothing
        }
        (Copy::Held(_), Copy::Missing) => Step::Add(Where::ICloud),
        (Copy::Missing, Copy::Held(_)) => Step::Add(Where::ThisMac),
        (Copy::Held(mine), Copy::Held(theirs)) if mine == theirs => Step::Nothing,
        (Copy::Held(_), Copy::Held(_)) => Step::Differ,
    }
}

/// The value a [`Step::Add`] `at` one place copies: the other copy's.
pub(crate) fn source<'a, V>(
    at: Where,
    this_mac: &'a Copy<V>,
    icloud: &'a Copy<V>,
) -> Option<&'a V> {
    let from = match at {
        Where::ThisMac => icloud,
        Where::ICloud => this_mac,
    };
    match from {
        Copy::Held(value) => Some(value),
        Copy::Missing | Copy::Unreadable(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINE: Copy<&str> = Copy::Held("mine");
    const THEIRS: Copy<&str> = Copy::Held("theirs");
    const NONE: Copy<&str> = Copy::Missing;
    /// `errSecInteractionNotAllowed`: the Mac has not been unlocked since it started.
    const LOCKED: Copy<&str> = Copy::Unreadable(-25308);

    #[test]
    fn no_key_yet_adds_nothing() {
        assert_eq!(step(&NONE, &NONE), Step::Nothing);
    }

    #[test]
    fn a_key_from_before_icloud_is_copied_into_it() {
        assert_eq!(step(&MINE, &NONE), Step::Add(Where::ICloud));
        assert_eq!(source(Where::ICloud, &MINE, &NONE), Some(&"mine"));
    }

    #[test]
    fn a_key_from_another_mac_is_kept_on_this_one() {
        assert_eq!(step(&NONE, &THEIRS), Step::Add(Where::ThisMac));
        assert_eq!(source(Where::ThisMac, &NONE, &THEIRS), Some(&"theirs"));
    }

    #[test]
    fn two_copies_of_one_key_are_left_alone() {
        assert_eq!(step(&MINE, &Copy::Held("mine")), Step::Nothing);
    }

    #[test]
    fn another_macs_key_never_replaces_this_macs() {
        assert_eq!(step(&MINE, &THEIRS), Step::Differ);
    }

    #[test]
    fn nothing_is_done_on_a_partial_view() {
        for other in [MINE, NONE, LOCKED] {
            assert_eq!(step(&LOCKED, &other), Step::Nothing);
            assert_eq!(step(&other, &LOCKED), Step::Nothing);
        }
    }

    #[test]
    fn every_step_only_adds_where_nothing_is() {
        let all = [MINE, THEIRS, NONE, LOCKED];
        for this_mac in &all {
            for icloud in &all {
                if let Step::Add(at) = step(this_mac, icloud) {
                    let target = match at {
                        Where::ThisMac => this_mac,
                        Where::ICloud => icloud,
                    };
                    assert_eq!(target, &NONE, "{this_mac:?} {icloud:?}");
                    assert!(source(at, this_mac, icloud).is_some());
                }
            }
        }
    }
}
