//! A rule's site: an exact host, or `*.host` for it and every subdomain.

use std::fmt;

use url::{Host, Url};

use crate::SiteRulesError;

/// A parsed site pattern.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SitePattern {
    /// The host, lowercase, with no leading `*.`.
    host: String,
    /// Subdomains match too.
    wildcard: bool,
}

impl SitePattern {
    /// Reads what the human typed: `bank.example`, `*.bank.example`, or a URL, whose
    /// host is kept. Scheme, port and path are dropped.
    ///
    /// # Errors
    /// [`SiteRulesError::BadSite`] for anything that is not a host, and for a wildcard
    /// over a public suffix alone, such as `*.com` or `*.co.uk`.
    pub fn parse(input: &str) -> Result<Self, SiteRulesError> {
        let bad = || SiteRulesError::BadSite(input.trim().to_owned());
        let trimmed = input.trim();
        let (wildcard, rest) = match trimmed.strip_prefix("*.") {
            Some(rest) => (true, rest),
            None => (false, trimmed),
        };
        let host = host_of(rest).ok_or_else(bad)?;
        if wildcard && is_public_suffix(&host) {
            return Err(bad());
        }
        Ok(Self { host, wildcard })
    }

    /// The pattern for exactly the host of `url`, as an agent's rule is kept.
    #[must_use]
    pub fn for_url(url: &Url) -> Option<Self> {
        let host = url.host_str().filter(|h| !h.is_empty())?;
        Some(Self {
            host: host.to_ascii_lowercase(),
            wildcard: false,
        })
    }

    /// True when `host` is this site, or a subdomain of it for a wildcard.
    #[must_use]
    pub fn matches_host(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        if host == self.host {
            return true;
        }
        self.wildcard
            && host
                .strip_suffix(&self.host)
                .is_some_and(|head| head.ends_with('.'))
    }

    /// True when `url` is on this site.
    #[must_use]
    pub fn matches(&self, url: &Url) -> bool {
        url.host_str().is_some_and(|h| self.matches_host(h))
    }

    /// The host, without `*.`.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// True for `*.host`.
    #[must_use]
    pub fn is_wildcard(&self) -> bool {
        self.wildcard
    }
}

impl fmt::Display for SitePattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.wildcard {
            f.write_str("*.")?;
        }
        f.write_str(&self.host)
    }
}

/// The host in `input`, read as a URL when it has a scheme, as a bare host otherwise.
fn host_of(input: &str) -> Option<String> {
    if input.is_empty() || input.contains(char::is_whitespace) || input.contains('*') {
        return None;
    }
    let url = if input.contains("://") {
        Url::parse(input).ok()?
    } else {
        Url::parse(&format!("http://{input}")).ok()?
    };
    match url.host()? {
        Host::Domain(d) if !d.is_empty() => Some(d.trim_end_matches('.').to_ascii_lowercase()),
        Host::Domain(_) => None,
        Host::Ipv4(ip) => Some(ip.to_string()),
        Host::Ipv6(ip) => Some(format!("[{ip}]")),
    }
}

/// True when `host` is a public suffix, such as `com` or `co.uk`, or a single label.
fn is_public_suffix(host: &str) -> bool {
    !host.contains('.') || psl::suffix_str(host).is_none_or(|s| s == host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn hosts_read_from_what_the_human_types() {
        let p = SitePattern::parse("  Bank.Example ").unwrap();
        assert_eq!(p.to_string(), "bank.example");
        assert!(!p.is_wildcard());
        let p = SitePattern::parse("https://mail.bank.example:8443/inbox?x=1").unwrap();
        assert_eq!(p.to_string(), "mail.bank.example");
        let p = SitePattern::parse("*.bank.example").unwrap();
        assert_eq!(p.to_string(), "*.bank.example");
        assert_eq!(SitePattern::parse("localhost").unwrap().host(), "localhost");
        assert_eq!(
            SitePattern::parse("127.0.0.1:8080").unwrap().host(),
            "127.0.0.1"
        );
    }

    #[test]
    fn nonsense_and_public_suffix_wildcards_are_refused() {
        for bad in [
            "",
            "   ",
            "two words",
            "a*.example",
            "*",
            "*.",
            "*.com",
            "*.co.uk",
            "*.localhost",
        ] {
            assert!(SitePattern::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_exact_host_matches_only_itself() {
        let p = SitePattern::parse("bank.example").unwrap();
        assert!(p.matches(&url("https://bank.example/login")));
        assert!(p.matches(&url("http://BANK.example:8080/")));
        assert!(!p.matches(&url("https://www.bank.example/")));
        assert!(!p.matches(&url("https://notbank.example/")));
        assert!(!p.matches(&url("data:text/html,hi")));
    }

    #[test]
    fn a_wildcard_matches_the_site_and_its_subdomains() {
        let p = SitePattern::parse("*.bank.example").unwrap();
        assert!(p.matches(&url("https://bank.example/")));
        assert!(p.matches(&url("https://mail.bank.example/")));
        assert!(p.matches(&url("https://a.b.bank.example/")));
        assert!(!p.matches(&url("https://evilbank.example/")));
        assert!(!p.matches(&url("https://bank.example.evil/")));
    }

    #[test]
    fn an_agent_rule_keeps_the_exact_host() {
        let p = SitePattern::for_url(&url("https://Mail.Bank.example/x")).unwrap();
        assert_eq!(p.to_string(), "mail.bank.example");
        assert!(SitePattern::for_url(&url("about:blank")).is_none());
    }
}
