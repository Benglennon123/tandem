//! A minimal cookie model. Enough for matching, not a full RFC 6265 implementation yet.

use serde::{Deserialize, Serialize};

/// One stored cookie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cookie {
    /// Cookie name.
    pub name: String,
    /// Cookie value.
    pub value: String,
    /// Domain without a leading dot. Matches itself and its subdomains.
    pub domain: String,
    /// Path prefix. Defaults to `/`.
    pub path: String,
    /// Only sent over HTTPS.
    pub secure: bool,
    /// Hidden from page scripts.
    pub http_only: bool,
}

impl Cookie {
    /// Creates a cookie with path `/` and no flags.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        value: impl Into<String>,
        domain: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            domain: domain.into().trim_start_matches('.').to_owned(),
            path: "/".to_owned(),
            secure: false,
            http_only: false,
        }
    }

    /// True if `other` would overwrite this cookie.
    #[must_use]
    pub fn same_identity(&self, other: &Cookie) -> bool {
        self.name == other.name && self.domain == other.domain && self.path == other.path
    }

    /// True if this cookie should be sent for the given request.
    #[must_use]
    pub fn matches(&self, host: &str, path: &str, secure: bool) -> bool {
        let domain_ok = host == self.domain
            || host
                .strip_suffix(&self.domain)
                .is_some_and(|rest| rest.ends_with('.'));
        domain_ok && path.starts_with(&self.path) && (secure || !self.secure)
    }
}
