//! Session state shared between engines.
//!
//! A task that starts in the light engine can escalate to a visible CEF tab. For that to
//! work, both engines must see the same cookies and storage. This crate owns that state.
//!
//! Today it is an in-memory cookie jar keyed by [`SessionId`]. Next steps:
//! - persist to the profile directory,
//! - sync with CEF's cookie manager in both directions,
//! - add `localStorage` and `sessionStorage`.

pub mod cookie;

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use tandem_core::SessionId;
use url::Url;

pub use cookie::Cookie;

/// Errors from the session store.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The URL has no host, so no cookie can apply to it.
    #[error("url has no host: {0}")]
    NoHost(Url),
}

/// Thread-safe cookie store shared by all engines.
#[derive(Debug, Default)]
pub struct SessionStore {
    jars: Mutex<HashMap<SessionId, Vec<Cookie>>>,
}

impl SessionStore {
    /// Creates an empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores a cookie, replacing any with the same name, domain and path.
    pub fn set(&self, session: SessionId, cookie: Cookie) {
        let mut jars = self.jars.lock().unwrap_or_else(PoisonError::into_inner);
        let jar = jars.entry(session).or_default();
        jar.retain(|c| !c.same_identity(&cookie));
        jar.push(cookie);
    }

    /// Returns the cookies that apply to `url` in `session`.
    ///
    /// # Errors
    /// Returns [`SessionError::NoHost`] if the URL has no host.
    pub fn cookies_for(&self, session: SessionId, url: &Url) -> Result<Vec<Cookie>, SessionError> {
        let host = url
            .host_str()
            .ok_or_else(|| SessionError::NoHost(url.clone()))?;
        let secure = url.scheme() == "https";
        let jars = self.jars.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(jars
            .get(&session)
            .map(|jar| {
                jar.iter()
                    .filter(|c| c.matches(host, url.path(), secure))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn cookie_is_visible_on_subdomain_and_not_elsewhere() {
        let store = SessionStore::new();
        let s = SessionId::new();
        store.set(s, Cookie::new("sid", "abc", "example.com"));

        assert_eq!(
            store
                .cookies_for(s, &url("https://www.example.com/"))
                .unwrap()
                .len(),
            1
        );
        assert!(
            store
                .cookies_for(s, &url("https://example.org/"))
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .cookies_for(SessionId::new(), &url("https://example.com/"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn secure_cookie_is_not_sent_over_http() {
        let store = SessionStore::new();
        let s = SessionId::new();
        let mut c = Cookie::new("sid", "abc", "example.com");
        c.secure = true;
        store.set(s, c);

        assert!(
            store
                .cookies_for(s, &url("http://example.com/"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn setting_same_cookie_replaces_it() {
        let store = SessionStore::new();
        let s = SessionId::new();
        store.set(s, Cookie::new("sid", "old", "example.com"));
        store.set(s, Cookie::new("sid", "new", "example.com"));

        let got = store.cookies_for(s, &url("https://example.com/")).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].value, "new");
    }
}
