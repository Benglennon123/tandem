//! The notice a tab shows when its site's protected media will not play.
//!
//! Sites such as Spotify and Netflix lock their media with Widevine, and their
//! license servers unlock it only for browsers Google has verified. tandem is not
//! verified yet, so they refuse it. The engine reports each refusal. Left alone, the
//! site shows its own vague error, or skips track after track.
//!
//! [`Notices`] decides when to say so: once per site until tandem quits, and never
//! twice at once. [`notice`] and [`explanation`]
//! hold the copy. The card itself is the prompt card, drawn by the app.

use std::collections::{HashMap, HashSet};

use tandem_core::TabId;
use url::Url;

/// What one card says and offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeCopy {
    /// One line in the title style.
    pub title: String,
    /// The body.
    pub message: String,
    /// The filled button. Return presses it.
    pub accept: &'static str,
    /// The other button, if any. Escape presses it.
    pub decline: Option<&'static str>,
}

/// The first card: what happened, and that the rest of the page is fine.
#[must_use]
pub fn notice(site: &str) -> NoticeCopy {
    NoticeCopy {
        title: format!("{site} won't play here yet"),
        message: "Its music and video are protected, and the site turned down tandem's \
                  request to unlock them. The rest of the page keeps working."
            .to_owned(),
        accept: "More information",
        decline: Some("Dismiss"),
    }
}

/// The card "More information" opens: why, and what to do meanwhile.
#[must_use]
pub fn explanation() -> NoticeCopy {
    NoticeCopy {
        title: "Why this happens".to_owned(),
        message: "Sites like Spotify and Netflix lock their music and video with Widevine. \
                  They unlock it only for browsers Google has verified, and tandem is not \
                  verified yet. Until it is, use the site's own app or another browser to play \
                  it."
        .to_owned(),
        accept: "OK",
        decline: None,
    }
}

/// The site a notice names: the page's host, such as `open.spotify.com`.
#[must_use]
pub fn site_of(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    matches!(url.scheme(), "https" | "http")
        .then(|| url.host_str().map(str::to_owned))
        .flatten()
}

/// Which tabs show a notice, and which sites you were told about. Lasts until
/// tandem quits.
#[derive(Debug, Default)]
pub struct Notices {
    /// Tabs with a notice on screen, and the site it names.
    open: HashMap<TabId, String>,
    /// Sites whose notice you closed. They are not named again.
    told: HashSet<String>,
}

impl Notices {
    /// The page in `tab`, on `site`, refused protected media. Returns true when a
    /// notice should show now, and records it as open.
    pub fn refused(&mut self, tab: TabId, site: &str) -> bool {
        if self.told.contains(site) || self.open.contains_key(&tab) {
            return false;
        }
        self.open.insert(tab, site.to_owned());
        true
    }

    /// You closed the notice in `tab`, with either button. Its site stays quiet from
    /// now on.
    pub fn closed(&mut self, tab: TabId) {
        if let Some(site) = self.open.remove(&tab) {
            self.told.insert(site);
        }
    }

    /// A new document loaded in `tab`. Returns true when its open notice should go,
    /// because the page moved to another site. Leaving that way is not closing it,
    /// so the site may say so again.
    pub fn page_loaded(&mut self, tab: TabId, site: Option<&str>) -> bool {
        let left = self
            .open
            .get(&tab)
            .is_some_and(|s| Some(s.as_str()) != site);
        if left {
            self.open.remove(&tab);
        }
        left
    }

    /// The tab closed or unloaded. Forget its notice.
    pub fn forget(&mut self, tab: TabId) {
        self.open.remove(&tab);
    }

    /// True while `tab` shows a notice.
    #[must_use]
    pub fn is_open(&self, tab: TabId) -> bool {
        self.open.contains_key(&tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPOTIFY: &str = "open.spotify.com";

    #[test]
    fn copy_is_calm_and_short() {
        for copy in [notice(SPOTIFY), explanation()] {
            let text = format!("{} {}", copy.title, copy.message);
            assert!(!text.contains('!'));
            assert!(!text.contains('\u{2014}'), "no em dashes");
            assert!(copy.title.len() <= 40, "{}", copy.title);
        }
        assert!(notice(SPOTIFY).title.starts_with(SPOTIFY));
        assert_eq!(notice(SPOTIFY).accept, "More information");
    }

    #[test]
    fn names_the_page_host() {
        assert_eq!(
            site_of("https://open.spotify.com/album/1").as_deref(),
            Some(SPOTIFY)
        );
        assert_eq!(site_of("about:blank"), None);
        assert_eq!(site_of("not a url"), None);
    }

    #[test]
    fn says_so_once_per_site() {
        let mut n = Notices::default();
        let (a, b) = (TabId::new(), TabId::new());
        assert!(n.refused(a, SPOTIFY));
        // Spotify skips through track after track. One card, not one per track.
        assert!(!n.refused(a, SPOTIFY));
        n.closed(a);
        assert!(!n.refused(a, SPOTIFY));
        n.page_loaded(a, Some(SPOTIFY));
        assert!(!n.refused(a, SPOTIFY), "not again after a reload");
        assert!(!n.refused(b, SPOTIFY), "nor in another tab");
        assert!(n.refused(b, "www.netflix.com"), "other sites still say so");
    }

    #[test]
    fn leaving_the_site_closes_the_notice() {
        let mut n = Notices::default();
        let tab = TabId::new();
        assert!(n.refused(tab, SPOTIFY));
        assert!(!n.page_loaded(tab, Some(SPOTIFY)), "same site keeps it");
        assert!(n.is_open(tab));
        assert!(n.page_loaded(tab, Some("example.com")));
        assert!(!n.is_open(tab));
    }

    #[test]
    fn closed_tabs_are_forgotten() {
        let mut n = Notices::default();
        let tab = TabId::new();
        assert!(n.refused(tab, SPOTIFY));
        n.forget(tab);
        assert!(!n.is_open(tab));
        assert!(n.refused(tab, SPOTIFY));
    }
}
