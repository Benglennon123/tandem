//! The cookie model and the RFC 6265 rules for storing and sending cookies.
//!
//! [`Cookie::from_set_cookie`] turns a `Set-Cookie` header into a stored cookie, or a
//! [`SessionError`] saying why it was rejected. [`Cookie::matches`] decides whether a
//! stored cookie goes out with a request. Both are pure. The jar in `lib.rs` owns state.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use url::{Host, Url};

use crate::SessionError;

/// Largest accepted `name=value` size in bytes, as in common browsers.
const MAX_NAME_VALUE_BYTES: usize = 4096;

/// The `SameSite` attribute of a cookie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SameSite {
    /// Sent only with same-site requests.
    Strict,
    /// Sent with same-site requests and top-level cross-site navigations.
    Lax,
    /// Sent with all requests. Requires `Secure`.
    None,
}

/// One stored cookie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cookie {
    /// Cookie name.
    pub name: String,
    /// Cookie value.
    pub value: String,
    /// Lowercase domain without a leading dot.
    pub domain: String,
    /// True if the cookie matches only `domain` itself, not its subdomains.
    #[serde(default)]
    pub host_only: bool,
    /// Path prefix. Defaults to `/`.
    pub path: String,
    /// Only sent over HTTPS.
    pub secure: bool,
    /// Hidden from page scripts.
    pub http_only: bool,
    /// The `SameSite` attribute, if the site sent a known value.
    #[serde(default)]
    pub same_site: Option<SameSite>,
    /// Expiry in Unix milliseconds. `None` means a session cookie.
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// Creation time in Unix milliseconds. Kept when a cookie is replaced.
    #[serde(default)]
    pub created_at: i64,
}

impl Cookie {
    /// Creates a session cookie for `domain` and its subdomains, with path `/` and no flags.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        value: impl Into<String>,
        domain: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            domain: domain.into().trim_start_matches('.').to_ascii_lowercase(),
            host_only: false,
            path: "/".to_owned(),
            secure: false,
            http_only: false,
            same_site: None,
            expires_at: None,
            created_at: now_ms(),
        }
    }

    /// Parses a `Set-Cookie` header received in the response to `url`.
    ///
    /// Applies the storage rules of RFC 6265 section 5.3 and the `Secure` rules of
    /// RFC 6265bis. `now` is in Unix milliseconds and sets the creation time and the
    /// `Max-Age` expiry. The result may already be expired, which means "delete".
    ///
    /// # Errors
    /// Returns a [`SessionError`] naming the rule the cookie broke.
    pub fn from_set_cookie(url: &Url, header: &str, now: i64) -> Result<Self, SessionError> {
        let host = url
            .host()
            .ok_or_else(|| SessionError::NoHost(url.clone()))?;
        let host_str = host_string(&host);
        let secure_origin = is_secure_scheme(url);

        let parsed =
            cookie::Cookie::parse(header).map_err(|e| SessionError::Unparsable(e.to_string()))?;
        let (name, value) = (parsed.name(), parsed.value());
        if name.len() + value.len() > MAX_NAME_VALUE_BYTES {
            return Err(SessionError::TooLarge);
        }

        // Max-Age wins over Expires. A zero or negative Max-Age means "expire now".
        let expires_at = if let Some(age) = parsed.max_age() {
            let secs = age.whole_seconds();
            Some(if secs <= 0 {
                0
            } else {
                now.saturating_add(secs.saturating_mul(1000))
            })
        } else {
            parsed
                .expires_datetime()
                .map(|t| t.unix_timestamp().saturating_mul(1000))
        };

        let (domain, host_only) = match parsed.domain().filter(|d| !d.is_empty()) {
            None => (host_str.clone(), true),
            Some(attr) => {
                let domain = normalize_domain(attr)
                    .ok_or_else(|| SessionError::Unparsable(format!("bad domain {attr}")))?;
                if is_public_suffix(&domain) {
                    // A public suffix may only set a cookie on itself, and only host-only.
                    if domain != host_str {
                        return Err(SessionError::PublicSuffix(domain));
                    }
                    (domain, true)
                } else if domain_match(&host, &host_str, &domain) {
                    (domain, false)
                } else {
                    return Err(SessionError::DomainMismatch {
                        domain,
                        host: host_str,
                    });
                }
            }
        };

        let path = match parsed.path() {
            Some(p) if p.starts_with('/') => p.to_owned(),
            _ => default_path(url.path()),
        };

        let secure = parsed.secure().unwrap_or(false);
        if secure && !secure_origin {
            return Err(SessionError::InsecureOrigin);
        }

        let same_site = parsed.same_site().map(|s| match s {
            cookie::SameSite::Strict => SameSite::Strict,
            cookie::SameSite::Lax => SameSite::Lax,
            cookie::SameSite::None => SameSite::None,
        });
        if same_site == Some(SameSite::None) && !secure {
            return Err(SessionError::SameSiteNoneWithoutSecure);
        }

        // Name prefixes from RFC 6265bis section 4.1.3.
        if starts_with_ignore_case(name, "__Secure-") && !secure {
            return Err(SessionError::PrefixViolation(name.to_owned()));
        }
        if starts_with_ignore_case(name, "__Host-") && !(secure && host_only && path == "/") {
            return Err(SessionError::PrefixViolation(name.to_owned()));
        }

        Ok(Self {
            name: name.to_owned(),
            value: value.to_owned(),
            domain,
            host_only,
            path,
            secure,
            http_only: parsed.http_only().unwrap_or(false),
            same_site,
            expires_at,
            created_at: now,
        })
    }

    /// True if `other` would overwrite this cookie.
    #[must_use]
    pub fn same_identity(&self, other: &Cookie) -> bool {
        self.name == other.name && self.domain == other.domain && self.path == other.path
    }

    /// True if the cookie survives a restart.
    #[must_use]
    pub fn is_persistent(&self) -> bool {
        self.expires_at.is_some()
    }

    /// True if the cookie has expired at `now`, in Unix milliseconds.
    #[must_use]
    pub fn is_expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|t| t <= now)
    }

    /// True if this cookie should be sent with a request to `url` at `now`.
    ///
    /// Checks domain, path, `Secure` and expiry per RFC 6265 section 5.4.
    /// `SameSite` is not checked here because it needs the request's initiator.
    #[must_use]
    pub fn matches(&self, url: &Url, now: i64) -> bool {
        let Some(host) = url.host() else {
            return false;
        };
        let host_str = host_string(&host);
        let domain_ok = if self.host_only {
            host_str == self.domain
        } else {
            domain_match(&host, &host_str, &self.domain)
        };
        domain_ok
            && path_match(url.path(), &self.path)
            && (is_secure_scheme(url) || !self.secure)
            && !self.is_expired(now)
    }
}

/// True if an insecure `new` cookie would shadow the secure `existing` one.
///
/// Implements "leave secure cookies alone" from RFC 6265bis section 5.7 step 15.
/// Callers only ask this when `new` arrived over an insecure scheme.
pub(crate) fn shadows_secure(existing: &Cookie, new: &Cookie) -> bool {
    let related =
        |a: &str, b: &str| a == b || a.strip_suffix(b).is_some_and(|rest| rest.ends_with('.'));
    existing.secure
        && !new.secure
        && existing.name == new.name
        && (related(&existing.domain, &new.domain) || related(&new.domain, &existing.domain))
        && path_match(&new.path, &existing.path)
}

/// True for schemes whose requests may carry `Secure` cookies.
pub(crate) fn is_secure_scheme(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "wss")
}

/// The current time in Unix milliseconds.
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The host as stored in a cookie: lowercase, IPv6 in brackets.
fn host_string(host: &Host<&str>) -> String {
    host.to_string().to_ascii_lowercase()
}

/// Lowercases a `Domain` attribute and converts it to ASCII. `None` if it is not a host.
fn normalize_domain(attr: &str) -> Option<String> {
    let attr = attr.trim_start_matches('.');
    Host::parse(attr)
        .ok()
        .map(|h| h.to_string().to_ascii_lowercase())
}

/// True if `domain` is itself a public suffix, such as `com` or `co.uk`.
fn is_public_suffix(domain: &str) -> bool {
    psl::suffix_str(domain).is_some_and(|s| s == domain)
}

/// Domain matching from RFC 6265 section 5.1.3. IP hosts only match themselves.
fn domain_match(host: &Host<&str>, host_str: &str, domain: &str) -> bool {
    if host_str == domain {
        return true;
    }
    matches!(host, Host::Domain(_))
        && host_str
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// Path matching from RFC 6265 section 5.1.4.
fn path_match(request_path: &str, cookie_path: &str) -> bool {
    request_path == cookie_path
        || (request_path.starts_with(cookie_path)
            && (cookie_path.ends_with('/') || request_path[cookie_path.len()..].starts_with('/')))
}

/// The default cookie path from RFC 6265 section 5.1.4: the request path up to its last `/`.
fn default_path(request_path: &str) -> String {
    match request_path.rfind('/') {
        Some(i) if i > 0 && request_path.starts_with('/') => request_path[..i].to_owned(),
        _ => "/".to_owned(),
    }
}

/// ASCII case-insensitive prefix check.
fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn parse(u: &str, h: &str) -> Result<Cookie, SessionError> {
        Cookie::from_set_cookie(&url(u), h, NOW)
    }

    #[test]
    fn no_domain_attribute_makes_a_host_only_cookie() {
        let c = parse("https://www.example.com/", "sid=abc").unwrap();
        assert_eq!(c.domain, "www.example.com");
        assert!(c.host_only);
        assert!(c.matches(&url("https://www.example.com/"), NOW));
        assert!(!c.matches(&url("https://a.www.example.com/"), NOW));
    }

    #[test]
    fn domain_attribute_covers_subdomains() {
        let c = parse("https://www.example.com/", "sid=abc; Domain=.Example.COM").unwrap();
        assert_eq!(c.domain, "example.com");
        assert!(!c.host_only);
        assert!(c.matches(&url("https://example.com/"), NOW));
        assert!(c.matches(&url("https://a.b.example.com/"), NOW));
        assert!(!c.matches(&url("https://notexample.com/"), NOW));
    }

    #[test]
    fn domain_that_does_not_match_the_host_is_rejected() {
        let err = parse("https://www.example.com/", "sid=abc; Domain=other.com").unwrap_err();
        assert!(matches!(err, SessionError::DomainMismatch { .. }));
        // A parent may not be set from a sibling, and a child may not be set from a parent.
        assert!(parse("https://a.example.com/", "x=1; Domain=b.example.com").is_err());
        assert!(parse("https://example.com/", "x=1; Domain=www.example.com").is_err());
    }

    #[test]
    fn public_suffix_domain_is_rejected() {
        let err = parse("https://www.example.co.uk/", "x=1; Domain=co.uk").unwrap_err();
        assert!(matches!(err, SessionError::PublicSuffix(d) if d == "co.uk"));
        assert!(matches!(
            parse("https://example.com/", "x=1; Domain=com"),
            Err(SessionError::PublicSuffix(_))
        ));
        // Private section entries count too.
        assert!(matches!(
            parse("https://me.github.io/", "x=1; Domain=github.io"),
            Err(SessionError::PublicSuffix(_))
        ));
    }

    #[test]
    fn public_suffix_host_may_set_a_host_only_cookie_on_itself() {
        let c = parse("http://localhost/", "x=1; Domain=localhost").unwrap();
        assert!(c.host_only);
        assert_eq!(c.domain, "localhost");
    }

    #[test]
    fn ip_hosts_match_only_themselves() {
        let c = parse("http://127.0.0.1/", "x=1; Domain=127.0.0.1").unwrap();
        assert!(c.matches(&url("http://127.0.0.1/"), NOW));
        assert!(parse("http://127.0.0.1/", "x=1; Domain=0.0.1").is_err());
    }

    #[test]
    fn missing_or_relative_path_uses_the_default_path() {
        assert_eq!(parse("https://e.com/a/b/c", "x=1").unwrap().path, "/a/b");
        assert_eq!(parse("https://e.com/a", "x=1").unwrap().path, "/");
        assert_eq!(parse("https://e.com/", "x=1").unwrap().path, "/");
        assert_eq!(
            parse("https://e.com/a/b", "x=1; Path=rel").unwrap().path,
            "/a"
        );
        assert_eq!(
            parse("https://e.com/a/b", "x=1; Path=/docs").unwrap().path,
            "/docs"
        );
    }

    #[test]
    fn path_matching_follows_rfc_6265() {
        assert!(path_match("/docs", "/docs"));
        assert!(path_match("/docs/a", "/docs"));
        assert!(path_match("/docs/a", "/docs/"));
        assert!(path_match("/anything", "/"));
        assert!(!path_match("/docsets", "/docs"));
        assert!(!path_match("/doc", "/docs"));
    }

    #[test]
    fn max_age_wins_over_expires() {
        let c = parse(
            "https://e.com/",
            "x=1; Expires=Wed, 21 Oct 2015 07:28:00 GMT; Max-Age=60",
        )
        .unwrap();
        assert_eq!(c.expires_at, Some(NOW + 60_000));
    }

    #[test]
    fn expires_sets_an_absolute_expiry() {
        let c = parse(
            "https://e.com/",
            "x=1; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
        )
        .unwrap();
        assert_eq!(c.expires_at, Some(1_445_412_480_000));
        assert!(c.is_expired(NOW));
        assert!(!c.matches(&url("https://e.com/"), NOW));
    }

    #[test]
    fn zero_or_negative_max_age_expires_at_once() {
        assert!(
            parse("https://e.com/", "x=1; Max-Age=0")
                .unwrap()
                .is_expired(NOW)
        );
        assert!(
            parse("https://e.com/", "x=1; Max-Age=-5")
                .unwrap()
                .is_expired(NOW)
        );
    }

    #[test]
    fn no_expiry_makes_a_session_cookie() {
        let c = parse("https://e.com/", "x=1").unwrap();
        assert!(!c.is_persistent());
        assert!(!c.is_expired(NOW));
    }

    #[test]
    fn flags_are_parsed() {
        let c = parse("https://e.com/", "x=1; Secure; HttpOnly; SameSite=Strict").unwrap();
        assert!(c.secure);
        assert!(c.http_only);
        assert_eq!(c.same_site, Some(SameSite::Strict));
        assert_eq!(
            parse("https://e.com/", "x=1; SameSite=lax")
                .unwrap()
                .same_site,
            Some(SameSite::Lax)
        );
        assert_eq!(
            parse("https://e.com/", "x=1; SameSite=bogus")
                .unwrap()
                .same_site,
            None
        );
    }

    #[test]
    fn secure_cookie_is_only_sent_over_https() {
        let c = parse("https://e.com/", "x=1; Secure").unwrap();
        assert!(c.matches(&url("https://e.com/"), NOW));
        assert!(c.matches(&url("wss://e.com/"), NOW));
        assert!(!c.matches(&url("http://e.com/"), NOW));
    }

    #[test]
    fn secure_cookie_from_http_is_rejected() {
        assert!(matches!(
            parse("http://e.com/", "x=1; Secure"),
            Err(SessionError::InsecureOrigin)
        ));
    }

    #[test]
    fn same_site_none_needs_secure() {
        assert!(matches!(
            parse("https://e.com/", "x=1; SameSite=None"),
            Err(SessionError::SameSiteNoneWithoutSecure)
        ));
        assert!(parse("https://e.com/", "x=1; SameSite=None; Secure").is_ok());
    }

    #[test]
    fn name_prefixes_are_enforced() {
        assert!(parse("https://e.com/", "__Secure-x=1").is_err());
        assert!(parse("https://e.com/", "__Secure-x=1; Secure").is_ok());
        assert!(parse("https://e.com/", "__Host-x=1; Secure; Path=/").is_ok());
        assert!(parse("https://e.com/", "__Host-x=1; Secure; Path=/; Domain=e.com").is_err());
        assert!(parse("https://e.com/a/b", "__Host-x=1; Secure").is_err());
    }

    #[test]
    fn malformed_and_oversized_cookies_are_rejected() {
        assert!(matches!(
            parse("https://e.com/", "novalue"),
            Err(SessionError::Unparsable(_))
        ));
        assert!(matches!(
            parse("https://e.com/", "=x"),
            Err(SessionError::Unparsable(_))
        ));
        let big = format!("x={}", "a".repeat(MAX_NAME_VALUE_BYTES));
        assert!(matches!(
            parse("https://e.com/", &big),
            Err(SessionError::TooLarge)
        ));
    }

    #[test]
    fn url_without_host_is_rejected() {
        assert!(matches!(
            parse("data:text/plain,hi", "x=1"),
            Err(SessionError::NoHost(_))
        ));
    }
}
