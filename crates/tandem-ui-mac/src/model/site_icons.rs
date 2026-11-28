//! Site icons for tiles and rows whose page has not reported a favicon yet.
//!
//! An Essential or an imported bookmark is only a URL until the human opens it.
//! `tandem-favicons` fetches its site's icon in the background and caches it by
//! origin. This holds the icons that arrived, says which tabs want one, and
//! picks what a tile or row shows: the page's own favicon first, then its
//! site's icon, then the letter.

use std::collections::HashMap;
use std::sync::Arc;

use tandem_favicons::origin_key;

use super::browser::Browser;
use super::tab::Tab;

/// Icons by origin key, shared by every tab on that origin.
#[derive(Debug, Default, Clone)]
pub struct SiteIcons {
    icons: HashMap<String, Arc<[u8]>>,
}

impl SiteIcons {
    /// Stores the icon for an origin. Returns true when it changed.
    pub fn set(&mut self, key: String, icon: Arc<[u8]>) -> bool {
        if self.icons.get(&key).is_some_and(|old| **old == *icon) {
            return false;
        }
        self.icons.insert(key, icon);
        true
    }

    /// The icon of `url`'s site, if one arrived.
    #[must_use]
    pub fn for_url(&self, url: &str) -> Option<&Arc<[u8]>> {
        if self.icons.is_empty() {
            return None;
        }
        self.icons.get(&origin_key(url)?)
    }

    /// What a tile or row for `tab` shows: its page's favicon, else its site's
    /// icon. `None` leaves the letter.
    #[must_use]
    pub fn shown<'a>(&'a self, tab: &'a Tab) -> Option<&'a Arc<[u8]>> {
        tab.favicon.as_ref().or_else(|| self.for_url(&tab.url))
    }
}

/// Pages whose site icons a window wants: its Essentials and pinned tabs, the
/// ones made by the welcome and imports, with no favicon of their own. Tabs the
/// human opens get theirs from the page as it loads.
#[must_use]
pub fn wanted(browser: &Browser) -> Vec<&str> {
    let pinned = browser.spaces().iter().flat_map(|s| s.pinned());
    browser
        .essentials()
        .iter()
        .chain(pinned)
        .filter_map(|id| browser.tab(*id))
        .filter(|t| t.favicon.is_none() && origin_key(&t.url).is_some())
        .map(|t| t.url.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(b: &[u8]) -> Arc<[u8]> {
        Arc::from(b)
    }

    #[test]
    fn page_favicon_wins_then_site_icon_then_letter() {
        let mut site = SiteIcons::default();
        let mut tab = Tab::new("https://mail.google.com/mail/u/0/", "Mail");
        assert_eq!(site.shown(&tab), None);
        assert!(site.set("https_mail.google.com".into(), icon(b"site")));
        assert_eq!(site.shown(&tab).map(|i| &**i), Some(&b"site"[..]));
        tab.favicon = Some(icon(b"page"));
        assert_eq!(site.shown(&tab).map(|i| &**i), Some(&b"page"[..]));
    }

    #[test]
    fn icons_are_shared_by_origin_only() {
        let mut site = SiteIcons::default();
        site.set("https_a.test".into(), icon(b"a"));
        assert!(site.for_url("https://a.test/one").is_some());
        assert!(site.for_url("https://a.test/two?x").is_some());
        assert!(site.for_url("http://a.test/").is_none());
        assert!(site.for_url("https://b.a.test/").is_none());
        assert!(site.for_url("about:blank").is_none());
    }

    #[test]
    fn setting_the_same_bytes_is_no_change() {
        let mut site = SiteIcons::default();
        assert!(site.set("k".into(), icon(b"a")));
        assert!(!site.set("k".into(), icon(b"a")));
        assert!(site.set("k".into(), icon(b"b")));
    }

    #[test]
    fn essentials_and_pinned_tabs_without_favicons_are_wanted() {
        let mut b = Browser::new("Personal");
        b.add_essential_page("https://essential.test/", "E");
        let pinned = b.open_tab("https://pinned.test/x", "P");
        b.set_pinned(pinned, true).ok();
        let with_icon = b.open_tab("https://has-icon.test/", "I");
        b.set_pinned(with_icon, true).ok();
        b.set_favicon(with_icon, Some(icon(b"x"))).ok();
        b.open_tab("https://plain-tab.test/", "T");
        b.open_tab("about:blank", "");
        let mut got = wanted(&b);
        got.sort_unstable();
        assert_eq!(got, ["https://essential.test/", "https://pinned.test/x"]);
    }
}
