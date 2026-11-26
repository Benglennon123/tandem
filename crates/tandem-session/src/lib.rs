//! Session state shared between engines.
//!
//! A task that starts in the light engine can escalate to a visible CEF tab. For that to
//! work, both engines must see the same cookies and storage. This crate owns that state.
//!
//! [`SessionStore`] holds one cookie jar per [`SessionId`]. It follows RFC 6265:
//! - [`SessionStore::set_cookie_header`] stores a `Set-Cookie` header against the
//!   request URL. It handles `Domain`, `Path`, `Expires`, `Max-Age`, `Secure`,
//!   `HttpOnly` and `SameSite`, host-only cookies, and replacement by name, domain
//!   and path. It rejects cookies for public suffixes and for domains the host does
//!   not domain-match.
//! - [`SessionStore::cookie_header`] builds the `Cookie` header for a request. It
//!   matches domain and path, sends `Secure` cookies only over https, skips expired
//!   cookies, and orders by path length, then creation time.
//!
//! [`SessionStore::open`] persists jars under a profile directory, one JSON file per
//! session. Writes run on a background thread. Session cookies are not saved.
//!
//! [`SitePermissions`] remembers which sites the human let use the camera, microphone,
//! location and the like, in `<profile>/permissions.json`.
//! [`SessionStore::open_private`] makes a private session for private windows. Its
//! cookies stay in memory, are never written to the profile, and are dropped when
//! [`SessionStore::close_private`] ends it.
//!
//! Not yet: `SameSite` enforcement on send, per-domain limits, sync with CEF's cookie
//! manager, and `localStorage` and `sessionStorage`.

pub mod cookie;
pub mod permissions;
mod persist;
mod private;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tandem_core::SessionId;
use url::Url;

pub use cookie::{Cookie, SameSite};
pub use permissions::{SitePermissions, origin_of};

use crate::cookie::{is_secure_scheme, now_ms, shadows_secure};
use crate::persist::{Jars, Persister};

/// Errors from the session store.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The URL has no host, so no cookie can apply to it.
    #[error("url has no host: {0}")]
    NoHost(Url),
    /// The `Set-Cookie` header could not be parsed.
    #[error("unparsable cookie: {0}")]
    Unparsable(String),
    /// The cookie's name and value are larger than browsers accept.
    #[error("cookie name and value exceed 4096 bytes")]
    TooLarge,
    /// The `Domain` attribute is a public suffix such as `com`.
    #[error("cookie domain is a public suffix: {0}")]
    PublicSuffix(String),
    /// The request host does not domain-match the `Domain` attribute.
    #[error("host {host} cannot set a cookie for domain {domain}")]
    DomainMismatch {
        /// The `Domain` attribute.
        domain: String,
        /// The request host.
        host: String,
    },
    /// A `Secure` cookie arrived over an insecure scheme.
    #[error("secure cookie set from an insecure origin")]
    InsecureOrigin,
    /// An insecure response tried to overwrite or shadow a `Secure` cookie.
    #[error("insecure origin cannot overwrite a secure cookie")]
    SecureShadowed,
    /// `SameSite=None` without `Secure`.
    #[error("SameSite=None requires Secure")]
    SameSiteNoneWithoutSecure,
    /// A `__Secure-` or `__Host-` cookie broke its prefix rules.
    #[error("cookie {0} breaks its name prefix rules")]
    PrefixViolation(String),
    /// Reading or writing the profile failed.
    #[error("io error at {path}: {source}")]
    Io {
        /// The file or directory involved.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// A cookie file is not valid JSON for this format.
    #[error("bad cookie file: {0}")]
    Json(serde_json::Error),
    /// A script tried to set an `HttpOnly` cookie, or to overwrite one.
    #[error("scripts cannot set or overwrite HttpOnly cookies")]
    HttpOnlyFromScript,
    /// A cookie file has a format version this build does not know.
    #[error("unknown cookie file version {0}")]
    UnknownVersion(u32),
}

/// Thread-safe cookie store shared by all engines.
///
/// [`SessionStore::new`] keeps everything in memory. [`SessionStore::open`] also
/// persists to a profile directory.
#[derive(Debug, Default)]
pub struct SessionStore {
    jars: Jars,
    persister: Option<Persister>,
    /// Sessions that live in memory only. See [`SessionStore::open_private`].
    private: Mutex<HashSet<SessionId>>,
}

impl SessionStore {
    /// Creates an empty in-memory store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a store backed by `profile`, loading saved cookies.
    ///
    /// Session cookies and expired cookies are dropped on load. Later changes are
    /// written in the background. See [`tandem_core::paths::default_profile_dir`].
    ///
    /// # Errors
    /// Returns [`SessionError::Io`] if the cookie directory exists but cannot be read,
    /// or the writer thread cannot start.
    pub fn open(profile: impl AsRef<Path>) -> Result<Self, SessionError> {
        let profile = profile.as_ref();
        let loaded = persist::load_all(profile, now_ms())?;
        tracing::info!(
            profile = %profile.display(),
            sessions = loaded.len(),
            "session store opened"
        );
        let jars: Jars = Arc::new(Mutex::new(loaded));
        let persister = Persister::start(profile, Arc::clone(&jars))?;
        Ok(Self {
            jars,
            persister: Some(persister),
            private: Mutex::default(),
        })
    }

    /// Stores a cookie, replacing any with the same name, domain and path.
    ///
    /// The replaced cookie's creation time is kept. An already expired cookie only
    /// deletes. No origin checks run here: this is for trusted sources such as a sync
    /// from CEF. Use [`SessionStore::set_cookie_header`] for network responses.
    pub fn set(&self, session: SessionId, cookie: Cookie) {
        let now = now_ms();
        let mut jars = self.lock();
        let jar = jars.entry(session).or_default();
        Self::upsert(jar, cookie, now);
        drop(jars);
        self.mark_dirty(session);
    }

    /// Stores the cookie from one `Set-Cookie` header received in the response to `url`.
    ///
    /// # Errors
    /// Returns the [`SessionError`] for the rule the cookie broke. The jar is unchanged.
    /// Callers fetching pages usually log this and carry on.
    pub fn set_cookie_header(
        &self,
        session: SessionId,
        url: &Url,
        header: &str,
    ) -> Result<(), SessionError> {
        self.set_cookie_header_at(session, url, header, now_ms())
    }

    /// [`SessionStore::set_cookie_header`] with an explicit clock, in Unix milliseconds.
    fn set_cookie_header_at(
        &self,
        session: SessionId,
        url: &Url,
        header: &str,
        now: i64,
    ) -> Result<(), SessionError> {
        let cookie = Cookie::from_set_cookie(url, header, now)?;
        let mut jars = self.lock();
        let jar = jars.entry(session).or_default();
        if !is_secure_scheme(url) && jar.iter().any(|old| shadows_secure(old, &cookie)) {
            return Err(SessionError::SecureShadowed);
        }
        tracing::debug!(%session, name = %cookie.name, domain = %cookie.domain, "cookie set");
        Self::upsert(jar, cookie, now);
        drop(jars);
        self.mark_dirty(session);
        Ok(())
    }

    /// Returns the cookies to send with a request to `url`, in `Cookie` header order.
    ///
    /// Longer paths come first. Equal paths are ordered by creation time.
    ///
    /// # Errors
    /// Returns [`SessionError::NoHost`] if the URL has no host.
    pub fn cookies_for(&self, session: SessionId, url: &Url) -> Result<Vec<Cookie>, SessionError> {
        self.cookies_for_at(session, url, now_ms())
    }

    /// [`SessionStore::cookies_for`] with an explicit clock, in Unix milliseconds.
    fn cookies_for_at(
        &self,
        session: SessionId,
        url: &Url,
        now: i64,
    ) -> Result<Vec<Cookie>, SessionError> {
        if url.host().is_none() {
            return Err(SessionError::NoHost(url.clone()));
        }
        let mut out: Vec<Cookie> = {
            let jars = self.lock();
            jars.get(&session)
                .map(|jar| {
                    jar.iter()
                        .filter(|c| c.matches(url, now))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        };
        // Stable sort, so cookies created in the same millisecond keep jar order.
        out.sort_by_key(|c| (std::cmp::Reverse(c.path.len()), c.created_at));
        Ok(out)
    }

    /// Returns the `Cookie` header value for a request to `url`, or `None` if no cookie
    /// applies.
    ///
    /// # Errors
    /// Returns [`SessionError::NoHost`] if the URL has no host.
    pub fn cookie_header(
        &self,
        session: SessionId,
        url: &Url,
    ) -> Result<Option<String>, SessionError> {
        Ok(header_value(&self.cookies_for(session, url)?))
    }

    /// Returns the value `document.cookie` reads for a page at `url`.
    ///
    /// Like [`SessionStore::cookie_header`], but `HttpOnly` cookies are left out. Empty
    /// when no cookie applies.
    ///
    /// # Errors
    /// Returns [`SessionError::NoHost`] if the URL has no host.
    pub fn script_cookie(&self, session: SessionId, url: &Url) -> Result<String, SessionError> {
        let cookies: Vec<Cookie> = self
            .cookies_for(session, url)?
            .into_iter()
            .filter(|c| !c.http_only)
            .collect();
        Ok(header_value(&cookies).unwrap_or_default())
    }

    /// Stores a cookie written by a script with `document.cookie = value` on a page at `url`.
    ///
    /// Same rules as [`SessionStore::set_cookie_header`], plus the script rules: the
    /// cookie may not be `HttpOnly`, and may not replace an `HttpOnly` cookie.
    ///
    /// # Errors
    /// Returns the [`SessionError`] for the rule the cookie broke. The jar is unchanged.
    pub fn set_script_cookie(
        &self,
        session: SessionId,
        url: &Url,
        value: &str,
    ) -> Result<(), SessionError> {
        let now = now_ms();
        let cookie = Cookie::from_set_cookie(url, value, now)?;
        if cookie.http_only {
            return Err(SessionError::HttpOnlyFromScript);
        }
        let protected = self
            .lock()
            .get(&session)
            .is_some_and(|jar| jar.iter().any(|c| c.http_only && c.same_identity(&cookie)));
        if protected {
            return Err(SessionError::HttpOnlyFromScript);
        }
        self.set_cookie_header_at(session, url, value, now)
    }

    /// Returns every unexpired cookie in `session`, in creation order.
    #[must_use]
    pub fn cookies(&self, session: SessionId) -> Vec<Cookie> {
        let now = now_ms();
        self.lock()
            .get(&session)
            .map(|jar| jar.iter().filter(|c| !c.is_expired(now)).cloned().collect())
            .unwrap_or_default()
    }

    /// Blocks until every change so far is on disk. Does nothing for an in-memory store.
    ///
    /// Dropping the store also flushes.
    pub fn flush(&self) {
        if let Some(p) = &self.persister {
            p.flush();
        }
    }

    /// Inserts or replaces `cookie` in `jar`, and drops expired cookies.
    fn upsert(jar: &mut Vec<Cookie>, mut cookie: Cookie, now: i64) {
        if let Some(i) = jar.iter().position(|c| c.same_identity(&cookie)) {
            cookie.created_at = jar[i].created_at;
            jar.remove(i);
            if !cookie.is_expired(now) {
                jar.insert(i, cookie);
            }
        } else if !cookie.is_expired(now) {
            jar.push(cookie);
        }
        jar.retain(|c| !c.is_expired(now));
    }

    /// Queues a background write if this store is persistent.
    fn mark_dirty(&self, session: SessionId) {
        if self.is_private(session) {
            return;
        }
        if let Some(p) = &self.persister {
            p.mark_dirty(session);
        }
    }

    /// Locks the jars. A poisoned lock still holds valid cookies, so it is recovered.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Vec<Cookie>>> {
        self.jars.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Joins cookies into a `Cookie` header value.
fn header_value(cookies: &[Cookie]) -> Option<String> {
    if cookies.is_empty() {
        return None;
    }
    let pairs: Vec<String> = cookies
        .iter()
        .map(|c| format!("{}={}", c.name, c.value))
        .collect();
    Some(pairs.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_cookies_skip_and_protect_http_only() {
        let store = SessionStore::new();
        let session = SessionId::new();
        let url = Url::parse("https://a.example.com/").unwrap();
        store
            .set_cookie_header(session, &url, "sid=1; HttpOnly")
            .unwrap();
        store
            .set_script_cookie(session, &url, "theme=dark")
            .unwrap();
        assert_eq!(store.script_cookie(session, &url).unwrap(), "theme=dark");
        assert!(matches!(
            store.set_script_cookie(session, &url, "sid=2"),
            Err(SessionError::HttpOnlyFromScript)
        ));
        assert!(matches!(
            store.set_script_cookie(session, &url, "x=1; HttpOnly"),
            Err(SessionError::HttpOnlyFromScript)
        ));
        let header = store.cookie_header(session, &url).unwrap().unwrap();
        assert_eq!(header, "sid=1; theme=dark");
    }

    const NOW: i64 = 1_800_000_000_000;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn header(store: &SessionStore, s: SessionId, u: &str, now: i64) -> Option<String> {
        header_value(&store.cookies_for_at(s, &url(u), now).unwrap())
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
    fn setting_same_cookie_replaces_it_and_keeps_creation_time() {
        let store = SessionStore::new();
        let s = SessionId::new();
        let u = url("https://example.com/");
        store.set_cookie_header_at(s, &u, "sid=old", NOW).unwrap();
        store
            .set_cookie_header_at(s, &u, "sid=new", NOW + 5)
            .unwrap();

        let got = store.cookies_for_at(s, &u, NOW + 10).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].value, "new");
        assert_eq!(got[0].created_at, NOW);
    }

    #[test]
    fn different_path_or_domain_does_not_replace() {
        let store = SessionStore::new();
        let s = SessionId::new();
        let u = url("https://www.example.com/a/b");
        store
            .set_cookie_header_at(s, &u, "x=1; Path=/", NOW)
            .unwrap();
        store
            .set_cookie_header_at(s, &u, "x=2; Path=/a", NOW)
            .unwrap();
        store
            .set_cookie_header_at(s, &u, "x=3; Path=/; Domain=example.com", NOW)
            .unwrap();
        assert_eq!(store.cookies_for_at(s, &u, NOW).unwrap().len(), 3);
    }

    #[test]
    fn expired_set_cookie_deletes_the_stored_one() {
        let store = SessionStore::new();
        let s = SessionId::new();
        let u = url("https://example.com/");
        store
            .set_cookie_header_at(s, &u, "sid=abc; Max-Age=3600", NOW)
            .unwrap();
        store
            .set_cookie_header_at(s, &u, "sid=; Max-Age=0", NOW)
            .unwrap();
        assert_eq!(header(&store, s, "https://example.com/", NOW), None);
    }

    #[test]
    fn expired_cookies_are_not_sent() {
        let store = SessionStore::new();
        let s = SessionId::new();
        let u = url("https://example.com/");
        store
            .set_cookie_header_at(s, &u, "a=1; Max-Age=10", NOW)
            .unwrap();
        assert_eq!(
            header(&store, s, "https://example.com/", NOW).as_deref(),
            Some("a=1")
        );
        assert_eq!(
            header(&store, s, "https://example.com/", NOW + 10_000),
            None
        );
    }

    #[test]
    fn header_orders_by_path_length_then_creation() {
        let store = SessionStore::new();
        let s = SessionId::new();
        let u = url("https://example.com/docs/page");
        store
            .set_cookie_header_at(s, &u, "b=2; Path=/", NOW)
            .unwrap();
        store
            .set_cookie_header_at(s, &u, "a=1; Path=/", NOW + 1)
            .unwrap();
        store
            .set_cookie_header_at(s, &u, "c=3; Path=/docs", NOW + 2)
            .unwrap();
        store
            .set_cookie_header_at(s, &u, "d=4; Path=/other", NOW + 3)
            .unwrap();

        assert_eq!(
            header(&store, s, "https://example.com/docs/page", NOW + 4).as_deref(),
            Some("c=3; b=2; a=1")
        );
    }

    #[test]
    fn rejected_cookie_leaves_the_jar_unchanged() {
        let store = SessionStore::new();
        let s = SessionId::new();
        let u = url("https://www.example.com/");
        assert!(store.set_cookie_header(s, &u, "x=1; Domain=com").is_err());
        assert!(
            store
                .set_cookie_header(s, &u, "x=1; Domain=evil.com")
                .is_err()
        );
        assert!(store.cookies(s).is_empty());
    }

    #[test]
    fn insecure_origin_cannot_shadow_a_secure_cookie() {
        let store = SessionStore::new();
        let s = SessionId::new();
        store
            .set_cookie_header_at(s, &url("https://example.com/"), "sid=good; Secure", NOW)
            .unwrap();
        let err = store
            .set_cookie_header_at(s, &url("http://example.com/"), "sid=evil", NOW)
            .unwrap_err();
        assert!(matches!(err, SessionError::SecureShadowed));
        // Over https the overwrite is allowed.
        store
            .set_cookie_header_at(s, &url("https://example.com/"), "sid=new", NOW)
            .unwrap();
        assert_eq!(store.cookies(s)[0].value, "new");
    }

    #[test]
    fn cookie_header_is_none_without_cookies_and_errors_without_host() {
        let store = SessionStore::new();
        let s = SessionId::new();
        assert_eq!(
            store.cookie_header(s, &url("https://e.com/")).unwrap(),
            None
        );
        assert!(matches!(
            store.cookie_header(s, &url("data:text/plain,x")),
            Err(SessionError::NoHost(_))
        ));
    }

    #[test]
    fn persistence_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let s = SessionId::new();
        let other = SessionId::new();
        let u = url("https://www.example.com/app/x");
        {
            let store = SessionStore::open(dir.path()).unwrap();
            store
                .set_cookie_header(
                    s,
                    &u,
                    "keep=1; Max-Age=3600; Secure; HttpOnly; SameSite=Lax",
                )
                .unwrap();
            store
                .set_cookie_header(s, &u, "wide=2; Domain=example.com; Path=/; Max-Age=3600")
                .unwrap();
            store.set_cookie_header(s, &u, "session=3").unwrap();
            store
                .set_cookie_header(other, &u, "o=4; Max-Age=3600")
                .unwrap();
            store.flush();
            assert!(
                dir.path()
                    .join("cookies")
                    .join(format!("{s}.json"))
                    .exists()
            );
        }

        let store = SessionStore::open(dir.path()).unwrap();
        let got = store.cookies(s);
        let names: Vec<&str> = got.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["keep", "wide"]);
        let keep = &got[0];
        assert_eq!(keep.domain, "www.example.com");
        assert!(keep.host_only && keep.secure && keep.http_only);
        assert_eq!(keep.path, "/app");
        assert_eq!(keep.same_site, Some(SameSite::Lax));
        assert_eq!(
            store
                .cookie_header(s, &url("https://www.example.com/app/y"))
                .unwrap()
                .as_deref(),
            Some("keep=1; wide=2")
        );
        assert_eq!(store.cookies(other).len(), 1);
    }

    #[test]
    fn deleting_the_last_cookie_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let s = SessionId::new();
        let u = url("https://example.com/");
        let file = dir.path().join("cookies").join(format!("{s}.json"));
        let store = SessionStore::open(dir.path()).unwrap();
        store.set_cookie_header(s, &u, "a=1; Max-Age=3600").unwrap();
        store.flush();
        assert!(file.exists());
        store.set_cookie_header(s, &u, "a=; Max-Age=0").unwrap();
        store.flush();
        assert!(!file.exists());
    }

    #[test]
    fn drop_writes_pending_changes() {
        let dir = tempfile::tempdir().unwrap();
        let s = SessionId::new();
        {
            let store = SessionStore::open(dir.path()).unwrap();
            store
                .set_cookie_header(s, &url("https://example.com/"), "a=1; Max-Age=3600")
                .unwrap();
        }
        assert_eq!(SessionStore::open(dir.path()).unwrap().cookies(s).len(), 1);
    }
}
