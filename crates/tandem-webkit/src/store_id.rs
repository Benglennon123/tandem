//! Which WebKit data store holds a profile's sign-ins.
//!
//! WebKit names its stores by UUID and keeps them all in one folder per app, whatever
//! tandem's own profile folder is. So the name comes from that folder and the space's
//! session: two spaces, or two checkouts, never share a sign-in.

use std::fmt::Write as _;
use std::path::Path;

use sha2::{Digest as _, Sha256};
use tandem_core::SessionId;

/// The store's UUID for the tandem profile in `root` and a space's `session`. `None`
/// is the Default profile. The same every launch.
#[must_use]
pub fn store_id(root: &Path, session: Option<SessionId>) -> String {
    let mut hash = Sha256::new();
    hash.update(b"tandem webkit store\0");
    hash.update(root.as_os_str().as_encoded_bytes());
    hash.update(b"\0");
    hash.update(session.map(|s| s.to_string()).unwrap_or_default());
    let mut id = String::with_capacity(36);
    for (at, byte) in hash.finalize().iter().take(16).enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        // The version and variant bits of a name-based UUID.
        let byte = match at {
            6 => (byte & 0x0f) | 0x80,
            8 => (byte & 0x3f) | 0x80,
            _ => *byte,
        };
        let _ = write!(id, "{byte:02x}");
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_space_and_profile_has_its_own_store() {
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let work = SessionId::new();
        let ids = [
            store_id(a, None),
            store_id(a, Some(work)),
            store_id(a, Some(SessionId::new())),
            store_id(b, None),
            store_id(b, Some(work)),
        ];
        for (at, id) in ids.iter().enumerate() {
            assert!(!ids[at + 1..].contains(id), "{at}");
        }
    }

    #[test]
    fn the_id_is_stable_and_a_uuid() {
        // Changing this signs everyone out of their streaming sites.
        let id = store_id(Path::new("/profile"), None);
        assert_eq!(id, store_id(Path::new("/profile"), None));
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'8');
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    }
}
