//! Tailors as the engine applies them: which pages they match, and the set the engine
//! holds. `tandem-tailors` owns the stored form, approval and review. See
//! `docs/adr/0052-tailors-fit-a-site-to-you.md`.

use std::fmt;

use serde::{Deserialize, Serialize};
use url::Url;

/// Where a tailor applies: one host, such as `www.youtube.com`, or a domain and every
/// host under it, written `*.youtube.com`. Either may name a port. Both `http` and
/// `https` match. Paths never take part.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SitePattern {
    host: String,
    any_under: bool,
    port: Option<u16>,
}

/// Why a site pattern was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadPattern(pub String);

impl fmt::Display for BadPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadPattern {}

impl SitePattern {
    /// Reads a pattern. A pasted URL is taken for its host and port.
    ///
    /// # Errors
    /// The pattern is empty, has a path or a bad character, or stars a whole top level
    /// domain, such as `*.com`.
    pub fn parse(text: &str) -> Result<Self, BadPattern> {
        let bad = |why: &str| BadPattern(format!("`{text}` is not a site: {why}"));
        let mut rest = text.trim().to_ascii_lowercase();
        if let Some((scheme, after)) = rest.split_once("://") {
            if !matches!(scheme, "http" | "https") {
                return Err(bad("only http and https sites"));
            }
            rest = after
                .split(['/', '?', '#'])
                .next()
                .unwrap_or_default()
                .to_owned();
        } else if rest.contains(['/', '?', '#']) {
            return Err(bad("leave out the path"));
        }
        let any_under = rest.starts_with("*.");
        if any_under {
            rest.drain(..2);
        }
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => {
                let port = port
                    .parse::<u16>()
                    .map_err(|_| bad("the port is not a number"))?;
                (host.to_owned(), Some(port))
            }
            _ => (rest, None),
        };
        if host.is_empty() {
            return Err(bad("it is empty"));
        }
        let ok = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
        if !host.chars().all(ok) || host.split('.').any(str::is_empty) {
            return Err(bad("use a host such as www.example.com"));
        }
        if any_under && !host.contains('.') {
            return Err(bad("a star needs a domain, such as *.example.com"));
        }
        Ok(Self {
            host,
            any_under,
            port,
        })
    }

    /// The pattern for the one host `url` is on, with its port when it is not the
    /// scheme's own. `None` for a page that is not `http` or `https`.
    #[must_use]
    pub fn host_of(url: &str) -> Option<Self> {
        let url = Url::parse(url).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        Some(Self {
            host: url.host_str()?.to_ascii_lowercase(),
            any_under: false,
            port: url.port(),
        })
    }

    /// The same site widened to its domain: `www.youtube.com` becomes `*.youtube.com`.
    #[must_use]
    pub fn domain(&self) -> Self {
        let host = self.host.strip_prefix("www.").unwrap_or(&self.host);
        Self {
            host: host.to_owned(),
            any_under: host.contains('.'),
            port: self.port,
        }
    }

    /// The host part, without the star or the port.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Whether `url`'s page is on this site.
    #[must_use]
    pub fn matches(&self, url: &str) -> bool {
        let Ok(url) = Url::parse(url) else {
            return false;
        };
        if !matches!(url.scheme(), "http" | "https") {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        let host = host.to_ascii_lowercase();
        let on_host = host == self.host
            || (self.any_under
                && host
                    .strip_suffix(self.host.as_str())
                    .is_some_and(|sub| sub.ends_with('.')));
        on_host
            && self
                .port
                .is_none_or(|p| url.port_or_known_default() == Some(p))
    }
}

impl fmt::Display for SitePattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.any_under {
            f.write_str("*.")?;
        }
        f.write_str(&self.host)?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        Ok(())
    }
}

impl TryFrom<String> for SitePattern {
    type Error = BadPattern;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<SitePattern> for String {
    fn from(pattern: SitePattern) -> Self {
        pattern.to_string()
    }
}

/// When a tailor's script runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunAt {
    /// At `DOMContentLoaded`, once the page's markup is in.
    #[default]
    Ready,
    /// Before the page's own scripts.
    Start,
}

/// A tailor the engine applies: on, approved, with what it needs to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveTailor {
    /// Its stable ID. A page runs each tailor's script once.
    pub id: String,
    /// Its name, for console messages.
    pub name: String,
    /// Where it applies.
    pub sites: Vec<SitePattern>,
    /// A style sheet. May be empty.
    #[serde(default)]
    pub css: String,
    /// A script, or nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub js: Option<String>,
    /// When the script runs.
    #[serde(default)]
    pub run_at: RunAt,
}

impl ActiveTailor {
    /// Whether it applies to `url`'s page.
    #[must_use]
    pub fn matches(&self, url: &str) -> bool {
        self.sites.iter().any(|s| s.matches(url))
    }
}

/// Every tailor the engine applies, and the sites the human turned off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TailorSet {
    /// Grows with every change, so a page can tell an old set from a new one.
    pub generation: u64,
    /// The tailors that are on and approved.
    pub tailors: Vec<ActiveTailor>,
    /// Sites where no tailor applies.
    #[serde(default)]
    pub off: Vec<SitePattern>,
}

impl TailorSet {
    /// Whether the human turned tailors off on `url`'s site.
    #[must_use]
    pub fn is_off(&self, url: &str) -> bool {
        self.off.iter().any(|s| s.matches(url))
    }

    /// The tailors for `url`'s page, in order. None on a site turned off.
    #[must_use]
    pub fn matching(&self, url: &str) -> Vec<&ActiveTailor> {
        if self.is_off(url) {
            return Vec::new();
        }
        self.tailors.iter().filter(|t| t.matches(url)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> SitePattern {
        SitePattern::parse(text).unwrap()
    }

    #[test]
    fn a_host_matches_only_itself() {
        let site = p("www.youtube.com");
        assert!(site.matches("https://www.youtube.com/feed"));
        assert!(site.matches("http://WWW.youtube.com/"));
        assert!(!site.matches("https://youtube.com/"));
        assert!(!site.matches("https://m.youtube.com/"));
        assert!(!site.matches("https://www.youtube.com.evil.io/"));
        assert!(!site.matches("file:///www.youtube.com"));
    }

    #[test]
    fn a_star_matches_the_domain_and_under_it() {
        let site = p("*.youtube.com");
        assert!(site.matches("https://youtube.com/"));
        assert!(site.matches("https://m.youtube.com/"));
        assert!(site.matches("https://a.b.youtube.com/"));
        assert!(!site.matches("https://notyoutube.com/"));
        assert!(!site.matches("https://youtube.com.evil.io/"));
    }

    #[test]
    fn ports_match_when_named() {
        let site = p("127.0.0.1:8740");
        assert!(site.matches("http://127.0.0.1:8740/x"));
        assert!(!site.matches("http://127.0.0.1:8741/x"));
        assert!(p("example.com:443").matches("https://example.com/"));
        assert!(p("example.com").matches("http://example.com:8080/"));
    }

    #[test]
    fn patterns_read_hosts_and_pasted_urls() {
        assert_eq!(p(" WWW.YouTube.com ").to_string(), "www.youtube.com");
        assert_eq!(
            p("https://www.youtube.com/watch?v=1").to_string(),
            "www.youtube.com"
        );
        assert_eq!(p("*.example.com:8080").to_string(), "*.example.com:8080");
        for bad in [
            "",
            "*",
            "*.com",
            "example.com/feed",
            "ftp://x.com",
            "a..b",
            "a b.com",
            "x.com:http",
        ] {
            assert!(SitePattern::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_page_gives_its_host_and_its_domain() {
        let host = SitePattern::host_of("https://www.youtube.com/feed").unwrap();
        assert_eq!(host.to_string(), "www.youtube.com");
        assert_eq!(host.domain().to_string(), "*.youtube.com");
        let local = SitePattern::host_of("http://localhost:3000/").unwrap();
        assert_eq!(local.to_string(), "localhost:3000");
        assert_eq!(local.domain().to_string(), "localhost:3000");
        assert!(SitePattern::host_of("about:blank").is_none());
    }

    #[test]
    fn patterns_round_trip_as_strings() {
        let json = serde_json::to_string(&p("*.example.com")).unwrap();
        assert_eq!(json, "\"*.example.com\"");
        assert_eq!(
            serde_json::from_str::<SitePattern>(&json).unwrap(),
            p("*.example.com")
        );
        assert!(serde_json::from_str::<SitePattern>("\"a/b\"").is_err());
    }

    #[test]
    fn a_site_turned_off_gets_nothing() {
        let tailor = |id: &str, site: &str| ActiveTailor {
            id: id.to_owned(),
            name: id.to_owned(),
            sites: vec![p(site)],
            css: String::new(),
            js: None,
            run_at: RunAt::Ready,
        };
        let mut set = TailorSet {
            generation: 1,
            tailors: vec![tailor("a", "*.youtube.com"), tailor("b", "example.com")],
            off: vec![],
        };
        let ids = |set: &TailorSet, url| {
            set.matching(url)
                .iter()
                .map(|t| t.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&set, "https://www.youtube.com/"), ["a"]);
        set.off.push(p("www.youtube.com"));
        assert!(ids(&set, "https://www.youtube.com/").is_empty());
        assert_eq!(ids(&set, "https://m.youtube.com/"), ["a"]);
    }
}
