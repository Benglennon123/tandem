//! Link rules: which space a link from another app opens in, by its site.
//!
//! A [`LinkRule`] pairs a [`LinkSite`], such as `github.com/work`, with a space.
//! Matching is plain data in and out. Which spaces exist is the caller's to say, so
//! a rule whose space is gone is passed over as if it were not there.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use tandem_core::SpaceKey;
use url::Url;

/// The longest first path part [`LinkSite::offers`] suggests. Longer ones are
/// IDs and titles, not places.
const MAX_OFFERED_PART: usize = 32;

/// The links a rule covers: a host, and maybe a port and the start of a path.
///
/// - A host covers its subdomains, so `example.com` covers `docs.example.com` and
///   `www.example.com`, never `notexample.com`. A host with no dot, such as
///   `localhost`, covers only itself.
/// - Without a port it covers every port. With one, only that port.
/// - A path covers whole parts, so `github.com/work` covers `github.com/work/app`,
///   never `github.com/workshop`. Upper and lower case are the same.
/// - `http` and `https` are the same. The query and fragment never count.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LinkSite {
    host: String,
    port: Option<u16>,
    path: Vec<String>,
}

/// What a human typed is not a site a rule can cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a site")]
pub struct NotASite;

impl LinkSite {
    /// Reads a site as typed or pasted: `github.com/work`, or a whole address. A
    /// leading `www.` or `*.` and a closing `*` say nothing more, so they go.
    ///
    /// # Errors
    ///
    /// [`NotASite`] when there is no host in it, or it is no web address.
    pub fn parse(typed: &str) -> Result<Self, NotASite> {
        let typed = typed.trim();
        let (scheme, rest) = typed.split_once("://").unwrap_or(("https", typed));
        let rest = rest.strip_prefix("*.").unwrap_or(rest);
        // A path alone. The parser would take its first part for the host.
        if rest.starts_with(['/', '\\']) {
            return Err(NotASite);
        }
        let url = Url::parse(&format!("{scheme}://{rest}")).map_err(|_| NotASite)?;
        let mut site = Self::of(&url).ok_or(NotASite)?;
        // Someone pasted a login or wrote an email address.
        if !url.username().is_empty() || url.password().is_some() {
            return Err(NotASite);
        }
        if let Some(bare) = site.host.strip_prefix("www.").filter(|h| h.contains('.')) {
            site.host = bare.to_owned();
        }
        if site.path.last().is_some_and(|p| p == "*") {
            site.path.pop();
        }
        Ok(site)
    }

    /// Host, port and path of a web address, as it is.
    fn of(url: &Url) -> Option<Self> {
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let host = url.host_str()?.trim_end_matches('.');
        if host.is_empty() {
            return None;
        }
        Some(Self {
            host: host.to_owned(),
            port: url.port(),
            path: url
                .path_segments()
                .into_iter()
                .flatten()
                .filter(|p| !p.is_empty())
                .map(str::to_lowercase)
                .collect(),
        })
    }

    /// The sites worth a rule for a link to `url`, widest first: its host, then its
    /// host with the first part of its path, such as an organisation on GitHub.
    #[must_use]
    pub fn offers(url: &str) -> Vec<Self> {
        let Ok(mut site) = Self::parse(url) else {
            return Vec::new();
        };
        let first = site.path.drain(..).next();
        let mut offers = vec![site.clone()];
        // A name with a dot is a file, such as `index.html`.
        if let Some(part) = first.filter(|p| p.len() <= MAX_OFFERED_PART && !p.contains('.')) {
            site.path.push(part);
            offers.push(site);
        }
        offers
    }

    /// True when a link to `url` is on this site.
    #[must_use]
    pub fn covers(&self, url: &str) -> bool {
        Url::parse(url).is_ok_and(|url| self.covers_url(&url))
    }

    fn covers_url(&self, url: &Url) -> bool {
        let Some(link) = Self::of(url) else {
            return false;
        };
        let host = link.host == self.host
            || self.host.contains('.')
                && link
                    .host
                    .strip_suffix(&self.host)
                    .is_some_and(|sub| sub.ends_with('.'));
        host && self
            .port
            .is_none_or(|p| url.port_or_known_default() == Some(p))
            && link.path.starts_with(&self.path)
    }

    /// How narrow the site is. Of the sites that cover one link, the greatest is the
    /// most specific: the longest host, then a port, then the longest path.
    fn narrowness(&self) -> (usize, bool, usize) {
        (self.host.len(), self.port.is_some(), self.path.len())
    }
}

impl fmt::Display for LinkSite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.host)?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        for part in &self.path {
            write!(f, "/{part}")?;
        }
        Ok(())
    }
}

impl TryFrom<String> for LinkSite {
    type Error = NotASite;

    fn try_from(s: String) -> Result<Self, NotASite> {
        Self::parse(&s)
    }
}

impl From<LinkSite> for String {
    fn from(site: LinkSite) -> Self {
        site.to_string()
    }
}

/// Links from other apps to one site open in one space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRule {
    /// The links it covers.
    pub site: LinkSite,
    /// The space they open in.
    pub space: SpaceKey,
}

/// The human's link rules, in the order they were made. One per site.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct LinkRules(Vec<LinkRule>);

impl LinkRules {
    /// Every rule, oldest first.
    #[must_use]
    pub fn list(&self) -> &[LinkRule] {
        &self.0
    }

    /// Opens links to `site` in `space` from now on. A rule the site already has
    /// changes in place.
    pub fn set(&mut self, site: LinkSite, space: SpaceKey) {
        match self.0.iter_mut().find(|r| r.site == site) {
            Some(rule) => rule.space = space,
            None => self.0.push(LinkRule { site, space }),
        }
    }

    /// Changes the rule for `old` to `site` and `space`, keeping its place. Another
    /// rule `site` already had goes.
    pub fn replace(&mut self, old: &LinkSite, site: LinkSite, space: SpaceKey) {
        self.0.retain(|r| r.site == *old || r.site != site);
        match self.0.iter_mut().find(|r| r.site == *old) {
            Some(rule) => *rule = LinkRule { site, space },
            None => self.0.push(LinkRule { site, space }),
        }
    }

    /// Forgets the rule for `site`.
    pub fn remove(&mut self, site: &LinkSite) {
        self.0.retain(|r| r.site != *site);
    }

    /// The space a link to `url` opens in: that of the most specific rule that
    /// covers it, among the rules whose space `exists`.
    #[must_use]
    pub fn space_for(&self, url: &str, exists: impl Fn(SpaceKey) -> bool) -> Option<SpaceKey> {
        let url = Url::parse(url).ok()?;
        self.0
            .iter()
            .filter(|r| r.site.covers_url(&url) && exists(r.space))
            .max_by_key(|r| r.site.narrowness())
            .map(|r| r.space)
    }
}

impl<'de> Deserialize<'de> for LinkRules {
    /// Leaves out a rule it cannot read, so a slip in a file edited by hand costs
    /// that rule and not every setting.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut rules = Self::default();
        for value in Vec::<serde_json::Value>::deserialize(d)? {
            match serde_json::from_value::<LinkRule>(value) {
                Ok(rule) => rules.set(rule.site, rule.space),
                // The error can quote the site, so it is not logged.
                Err(_) => tracing::warn!("left out a link rule that cannot be read"),
            }
        }
        Ok(rules)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(s: &str) -> LinkSite {
        LinkSite::parse(s).unwrap()
    }

    fn covers(rule: &str, url: &str) -> bool {
        site(rule).covers(url)
    }

    #[test]
    fn sites_read_as_typed_or_pasted() {
        for (typed, want) in [
            ("github.com/work", "github.com/work"),
            ("  GitHub.com/Work/ ", "github.com/work"),
            (
                "https://www.github.com/work?tab=repos#top",
                "github.com/work",
            ),
            ("http://example.com", "example.com"),
            ("*.example.com", "example.com"),
            ("https://*.example.com/a/*", "example.com/a"),
            ("example.com.", "example.com"),
            ("localhost:3000", "localhost:3000"),
            ("example.com:443", "example.com"),
            ("127.0.0.1:8080/app", "127.0.0.1:8080/app"),
            ("[::1]:3000", "[::1]:3000"),
            ("www.com", "www.com"),
            ("go/links", "go/links"),
        ] {
            assert_eq!(site(typed).to_string(), want, "{typed}");
            assert_eq!(site(want), site(typed), "{want} reads back");
        }
    }

    #[test]
    fn what_is_no_site_is_refused() {
        for typed in [
            "",
            "   ",
            "/work",
            "https://",
            "my site.com",
            "you@example.com",
            "mailto:you@example.com",
            "file:///tmp/a.html",
            "ftp://example.com",
            "chrome://settings",
            ".",
        ] {
            assert_eq!(LinkSite::parse(typed), Err(NotASite), "{typed}");
        }
    }

    #[test]
    fn a_host_covers_itself_www_and_subdomains() {
        assert!(covers("example.com", "https://example.com"));
        assert!(covers("example.com", "http://example.com/a?b#c"));
        assert!(covers("example.com", "https://www.example.com/"));
        assert!(covers("www.example.com", "https://example.com/"));
        assert!(covers("example.com", "https://a.b.example.com/"));
        assert!(covers("example.com", "https://EXAMPLE.com./"));
        assert!(!covers("example.com", "https://notexample.com/"));
        assert!(!covers("example.com", "https://example.com.evil.test/"));
        assert!(!covers("example.com", "https://example.co/"));
        assert!(!covers("docs.example.com", "https://example.com/"));
        assert!(!covers("example.com", "https://example.com@evil.test/"));
        assert!(!covers(
            "example.com",
            "https://evil.test/?u=https://example.com/"
        ));
    }

    #[test]
    fn a_host_without_a_dot_covers_only_itself() {
        assert!(covers("localhost", "http://localhost:3000/"));
        assert!(!covers("localhost", "http://app.localhost/"));
        assert!(!covers("com", "https://example.com/"));
    }

    #[test]
    fn a_path_covers_whole_parts() {
        for url in [
            "https://github.com/work",
            "https://github.com/work/",
            "https://github.com/Work/app/pull/1?x=1",
            "https://github.com/work?tab=repositories",
            "https://github.com/work#readme",
            "https://github.com/a/../work",
        ] {
            assert!(covers("github.com/work", url), "{url}");
        }
        for url in [
            "https://github.com/workshop",
            "https://github.com/",
            "https://github.com/me/work",
            "https://github.com/?next=/work",
        ] {
            assert!(!covers("github.com/work", url), "{url}");
        }
        assert!(covers(
            "example.com/my work",
            "https://example.com/my%20work/a"
        ));
    }

    #[test]
    fn a_port_narrows_and_no_port_does_not() {
        assert!(covers("localhost:3000", "http://localhost:3000/a"));
        assert!(!covers("localhost:3000", "http://localhost:4000/"));
        assert!(!covers("localhost:3000", "http://localhost/"));
        assert!(covers("example.com", "https://example.com:8443/"));
        assert!(covers("example.com:80", "http://example.com/"));
        assert!(!covers("example.com:80", "https://example.com/"));
    }

    #[test]
    fn only_web_links_are_covered() {
        for url in [
            "file:///example.com/a",
            "mailto:a@example.com",
            "about:blank",
            "nonsense",
        ] {
            assert!(!covers("example.com", url), "{url}");
        }
    }

    #[test]
    fn addresses_by_number_cover_only_themselves() {
        assert!(covers("10.0.0.1", "http://10.0.0.1/"));
        assert!(!covers("10.0.0.1", "http://110.0.0.1/"));
        assert!(covers("[::1]", "http://[::1]:3000/"));
    }

    #[test]
    fn names_in_other_scripts_match_however_they_are_written() {
        assert!(covers("münchen.de", "https://xn--mnchen-3ya.de/"));
        assert!(covers("xn--mnchen-3ya.de", "https://www.münchen.de/"));
    }

    #[test]
    fn the_most_specific_rule_wins_whatever_the_order() {
        let sites = [
            "example.com",
            "example.com/a",
            "example.com/a/b",
            "docs.example.com",
            "example.com:8080",
        ];
        let keyed: Vec<_> = sites.iter().map(|s| (*s, SpaceKey::new())).collect();
        let key = |s: &str| keyed.iter().find(|(k, _)| *k == s).map(|(_, k)| *k);
        let mut forward = LinkRules::default();
        let mut backward = LinkRules::default();
        for (s, k) in &keyed {
            forward.set(site(s), *k);
        }
        for (s, k) in keyed.iter().rev() {
            backward.set(site(s), *k);
        }
        for (url, want) in [
            ("https://example.com/", Some("example.com")),
            ("https://example.com/a/c", Some("example.com/a")),
            ("https://example.com/a/b/c", Some("example.com/a/b")),
            ("https://docs.example.com/a/b", Some("docs.example.com")),
            ("https://example.com:8080/a/b", Some("example.com:8080")),
            ("https://other.test/", None),
        ] {
            let want = want.and_then(key);
            assert_eq!(forward.space_for(url, |_| true), want, "{url}");
            assert_eq!(backward.space_for(url, |_| true), want, "{url}");
        }
    }

    #[test]
    fn a_rule_whose_space_is_gone_is_passed_over() {
        let (gone, home) = (SpaceKey::new(), SpaceKey::new());
        let mut rules = LinkRules::default();
        rules.set(site("github.com/work"), gone);
        let url = "https://github.com/work/app";
        assert_eq!(rules.space_for(url, |k| k != gone), None);
        rules.set(site("github.com"), home);
        assert_eq!(rules.space_for(url, |k| k != gone), Some(home));
        assert_eq!(rules.space_for(url, |_| true), Some(gone));
    }

    #[test]
    fn a_site_has_one_rule() {
        let (a, b) = (SpaceKey::new(), SpaceKey::new());
        let mut rules = LinkRules::default();
        rules.set(site("one.test"), a);
        rules.set(site("two.test"), a);
        rules.set(site("https://www.one.test/"), b);
        assert_eq!(rules.list().len(), 2);
        assert_eq!(rules.list()[0].space, b);

        // Changed to a site another rule has: one is left, in the changed one's place.
        rules.replace(&site("one.test"), site("two.test"), b);
        assert_eq!(rules.list().len(), 1);
        assert_eq!(rules.list()[0].site, site("two.test"));
        assert_eq!(rules.list()[0].space, b);
        rules.replace(&site("two.test"), site("two.test"), a);
        assert_eq!(rules.list()[0].space, a);

        rules.remove(&site("two.test"));
        assert!(rules.list().is_empty());
    }

    #[test]
    fn offers_are_the_host_then_its_first_path_part() {
        let offers = |url: &str| -> Vec<String> {
            LinkSite::offers(url)
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(
            offers("https://www.github.com/Work/app/pull/1?x"),
            ["github.com", "github.com/work"]
        );
        assert_eq!(offers("https://example.com/"), ["example.com"]);
        assert_eq!(offers("https://example.com/index.html"), ["example.com"]);
        assert_eq!(
            offers(&format!("https://example.com/{}", "a".repeat(40))),
            ["example.com"]
        );
        assert_eq!(
            offers("http://localhost:3000/app"),
            ["localhost:3000", "localhost:3000/app"]
        );
        assert!(offers("file:///tmp/a.html").is_empty());
        // Whatever is offered covers the link it was offered for.
        let url = "https://www.github.com/Work/app/pull/1?x";
        assert!(LinkSite::offers(url).iter().all(|s| s.covers(url)));
    }
}
