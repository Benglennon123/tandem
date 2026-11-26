//! Private sessions: cookie jars that live in memory only.
//!
//! A private window gets its own [`SessionId`] from [`SessionStore::open_private`].
//! Its cookies are never written to the profile, and [`SessionStore::close_private`]
//! drops them when the last private window closes. Agents never get a private session.

use std::collections::HashSet;
use std::sync::{MutexGuard, PoisonError};

use tandem_core::SessionId;

use crate::SessionStore;

impl SessionStore {
    /// Starts a private session. Its cookies stay in memory and are never persisted.
    #[must_use]
    pub fn open_private(&self) -> SessionId {
        let session = SessionId::new();
        self.private_ids().insert(session);
        tracing::info!(%session, "private session opened");
        session
    }

    /// True if `session` came from [`SessionStore::open_private`] and is still open.
    #[must_use]
    pub fn is_private(&self, session: SessionId) -> bool {
        self.private_ids().contains(&session)
    }

    /// Ends a private session and forgets its cookies. Does nothing for other sessions.
    pub fn close_private(&self, session: SessionId) {
        if self.private_ids().remove(&session) {
            self.lock().remove(&session);
            tracing::info!(%session, "private session closed");
        }
    }

    /// Locks the set of private sessions. A poisoned lock still holds valid IDs.
    fn private_ids(&self) -> MutexGuard<'_, HashSet<SessionId>> {
        self.private.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn private_sessions_are_separate_and_forgotten() {
        let store = SessionStore::new();
        let normal = SessionId::new();
        let private = store.open_private();
        assert!(store.is_private(private));
        assert!(!store.is_private(normal));

        let site = url("https://example.com/");
        store
            .set_cookie_header(private, &site, "id=secret; Max-Age=3600")
            .unwrap();
        assert_eq!(store.cookie_header(normal, &site).unwrap(), None);
        assert_eq!(
            store.cookie_header(private, &site).unwrap().as_deref(),
            Some("id=secret")
        );

        store.close_private(private);
        assert!(!store.is_private(private));
        assert!(store.cookies(private).is_empty());
    }

    #[test]
    fn private_cookies_never_reach_the_profile() {
        let dir = std::env::temp_dir().join(format!("tandem-private-{}", SessionId::new()));
        let site = url("https://example.com/");
        let private = {
            let store = SessionStore::open(&dir).unwrap();
            let private = store.open_private();
            store
                .set_cookie_header(private, &site, "id=secret; Max-Age=3600")
                .unwrap();
            let normal = SessionId::new();
            store
                .set_cookie_header(normal, &site, "id=kept; Max-Age=3600")
                .unwrap();
            store.flush();
            private
        };
        let reopened = SessionStore::open(&dir).unwrap();
        assert!(reopened.cookies(private).is_empty());
        let saved = std::fs::read_dir(dir.join("cookies")).unwrap().count();
        assert_eq!(saved, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
