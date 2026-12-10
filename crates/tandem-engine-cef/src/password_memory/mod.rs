//! Remembers which fields were password fields, for "Show password".
//!
//! That button turns a password field into a plain text field. Nothing in the page
//! then says what it holds, so clearing password fields before an agent reads the page
//! would miss it. Chromium knows, but tells no embedder. So each document keeps its own
//! memory (`memory.js`), filled in each time focus moves: pressing the button moves
//! focus, and so does clicking into the field, both before the field changes.
//!
//! The memory is made the first time focus moves in a document, and lives in the
//! renderer, out of the page's reach. A field is known by itself, and by its name and
//! `id`, since a framework may swap the field for another. See ADR 0073, decision 6.

#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) mod browser;
#[cfg(feature = "cef")]
pub(crate) mod renderer;

/// Process message to a frame: empty the fields that were password fields. Its argument
/// is the ask's number.
const CLEAR_MESSAGE: &str = "tandem.passwords.clear";

/// Process message from a frame: the ask's number, and how many fields it emptied, or
/// -1 when it could not look.
const CLEARED_MESSAGE: &str = "tandem.passwords.cleared";

/// The memory.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const SCRIPT: &str = include_str!("memory.js");

#[cfg(test)]
mod tests {
    #[test]
    fn the_memory_leaves_nothing_in_the_page() {
        assert!(!super::SCRIPT.contains("globalThis"));
        assert!(!super::SCRIPT.contains("window"));
        assert!(!super::SCRIPT.contains("console"));
    }
}
