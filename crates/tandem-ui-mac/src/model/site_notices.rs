//! Notices a tab shows about its site, such as protected media that will not
//! play, or Bluetooth that is off when a sign-in needs it.
//!
//! [`Notices`] decides when to show one: once per site until tandem quits, and
//! never twice at once in a tab. [`NoticeCopy`] is what a card says. The card
//! itself is the prompt card, drawn by the app.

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
    /// Something on `site`, in `tab`, calls for a notice. Returns true when it
    /// should show now, and records it as open.
    pub fn due(&mut self, tab: TabId, site: &str) -> bool {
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
        assert!(n.due(a, SPOTIFY));
        // Spotify skips through track after track. One card, not one per track.
        assert!(!n.due(a, SPOTIFY));
        n.closed(a);
        assert!(!n.due(a, SPOTIFY));
        n.page_loaded(a, Some(SPOTIFY));
        assert!(!n.due(a, SPOTIFY), "not again after a reload");
        assert!(!n.due(b, SPOTIFY), "nor in another tab");
        assert!(n.due(b, "www.netflix.com"), "other sites still say so");
    }

    #[test]
    fn leaving_the_site_closes_the_notice() {
        let mut n = Notices::default();
        let tab = TabId::new();
        assert!(n.due(tab, SPOTIFY));
        assert!(!n.page_loaded(tab, Some(SPOTIFY)), "same site keeps it");
        assert!(n.is_open(tab));
        assert!(n.page_loaded(tab, Some("example.com")));
        assert!(!n.is_open(tab));
    }

    #[test]
    fn closed_tabs_are_forgotten() {
        let mut n = Notices::default();
        let tab = TabId::new();
        assert!(n.due(tab, SPOTIFY));
        n.forget(tab);
        assert!(!n.is_open(tab));
        assert!(n.due(tab, SPOTIFY));
    }
}
