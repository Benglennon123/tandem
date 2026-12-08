//! Sites that route their own links, as YouTube and GitHub do. Plain data, no CEF.
//!
//! Such a page catches a click on its link and shows the next page itself, in
//! the same document. A prefetch or prerender of that link is never used, and
//! a prerender boots a whole second copy of the app at the moment of the click,
//! competing with the page the human is looking at for CPU and network.
//!
//! `ahead.js` notices a page that pushes a new address into its own history and
//! stops loading ahead for the rest of that document. It tells the browser
//! process, which keeps the site's origin here for the session, so the site's
//! other pages and tabs stop at their first hover instead of their first click.
//! Kept in memory only, never written to the profile.

use std::collections::HashSet;

use url::Url;

/// Origins seen routing their own links this session.
#[derive(Debug, Default)]
pub(crate) struct Routed {
    origins: HashSet<String>,
}

#[cfg_attr(not(feature = "cef"), allow(dead_code))]
impl Routed {
    /// Notes that the page at `page` routed a link itself.
    pub(crate) fn learn(&mut self, page: &str) {
        if let Some(origin) = origin(page) {
            self.origins.insert(origin);
        }
    }

    /// True when `href`'s site was seen routing its own links.
    pub(crate) fn knows(&self, href: &str) -> bool {
        origin(href).is_some_and(|o| self.origins.contains(&o))
    }
}

/// The origin of an `http` or `https` address.
fn origin(href: &str) -> Option<String> {
    let url = Url::parse(href).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_learned_site_is_known_on_every_page() {
        let mut routed = Routed::default();
        routed.learn("https://www.youtube.com/watch?v=abc");
        assert!(routed.knows("https://www.youtube.com/@channel/videos"));
        assert!(routed.knows("https://www.youtube.com/"));
    }

    #[test]
    fn only_the_same_origin_is_known() {
        let mut routed = Routed::default();
        routed.learn("https://github.com/rust-lang/rust");
        assert!(!routed.knows("https://docs.github.com/en"));
        assert!(!routed.knows("http://github.com/rust-lang/rust"));
        assert!(!routed.knows("https://en.wikipedia.org/wiki/Web_browser"));
    }

    #[test]
    fn other_schemes_and_garbage_are_ignored() {
        let mut routed = Routed::default();
        routed.learn("about:blank");
        routed.learn("not a url");
        assert!(!routed.knows("about:blank"));
        assert!(!routed.knows(""));
    }
}
