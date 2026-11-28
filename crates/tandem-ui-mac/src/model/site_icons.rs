//! Site icons for tiles and rows whose page has not reported a favicon yet.
//!
//! An Essential or an imported bookmark is only a URL until the human opens it.
//! `tandem-favicons` fetches its site's icon in the background and caches it by
//! origin, with a second icon for dark tiles when the site has one. This holds
//! the icons that arrived, says which tabs want one, and lists what a tile or
//! row may show, best first: the page's own favicon, then its site's icons.
//! `model::icon_fit` picks the one that reads.

use std::collections::HashMap;
use std::sync::Arc;

use tandem_favicons::{SiteIcon, origin_key};

use super::browser::Browser;
use super::icon_fit::candidates;
use super::tab::Tab;

/// Icons by origin key, shared by every tab on that origin.
#[derive(Debug, Default, Clone)]
pub struct SiteIcons {
    icons: HashMap<String, SiteIcon>,
}

impl SiteIcons {
    /// Stores the icons for an origin. Returns true when they changed.
    pub fn set(&mut self, key: String, icon: SiteIcon) -> bool {
        if self.icons.get(&key).is_some_and(|old| *old == icon) {
            return false;
        }
        self.icons.insert(key, icon);
        true
    }

    /// The icons of `url`'s site, if they arrived.
    #[must_use]
    pub fn for_url(&self, url: &str) -> Option<&SiteIcon> {
        if self.icons.is_empty() {
            return None;
        }
        self.icons.get(&origin_key(url)?)
    }

    /// What a tile or row for `tab` may show in the dark or light appearance,
    /// best first: its page's favicon, then its site's icons. Empty leaves the
    /// letter.
    #[must_use]
    pub fn candidates(&self, tab: &Tab, dark: bool) -> Vec<Arc<[u8]>> {
        candidates(tab.favicon.as_ref(), self.for_url(&tab.url), dark)
    }
}

/// Pages whose site icons a window wants: its Essentials and pinned tabs, the
/// ones made by the welcome and imports. Tabs with a favicon of their own are
/// asked too, since the site may have an icon that reads better in the other
/// appearance. Other tabs get theirs from the page as it loads.
#[must_use]
pub fn wanted(browser: &Browser) -> Vec<&str> {
    let pinned = browser.spaces().iter().flat_map(|s| s.pinned());
    browser
        .essentials()
        .iter()
        .chain(pinned)
        .filter_map(|id| browser.tab(*id))
        .filter(|t| origin_key(&t.url).is_some())
        .map(|t| t.url.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(b: &[u8]) -> Arc<[u8]> {
        Arc::from(b)
    }

    fn site_icon(b: &[u8]) -> SiteIcon {
        SiteIcon::single(icon(b))
    }

    #[test]
    fn page_favicon_comes_first_then_site_icons() {
        let mut site = SiteIcons::default();
        let mut tab = Tab::new("https://mail.google.com/mail/u/0/", "Mail");
        assert!(site.candidates(&tab, true).is_empty());
        let both = SiteIcon {
            icon: icon(b"light"),
            dark: Some(icon(b"dark")),
        };
        assert!(site.set("https_mail.google.com".into(), both));
        assert_eq!(site.candidates(&tab, true), [icon(b"dark"), icon(b"light")]);
        tab.favicon = Some(icon(b"page"));
        assert_eq!(
            site.candidates(&tab, false),
            [icon(b"page"), icon(b"light"), icon(b"dark")]
        );
    }

    #[test]
    fn icons_are_shared_by_origin_only() {
        let mut site = SiteIcons::default();
        site.set("https_a.test".into(), site_icon(b"a"));
        assert!(site.for_url("https://a.test/one").is_some());
        assert!(site.for_url("https://a.test/two?x").is_some());
        assert!(site.for_url("http://a.test/").is_none());
        assert!(site.for_url("https://b.a.test/").is_none());
        assert!(site.for_url("about:blank").is_none());
    }

    #[test]
    fn setting_the_same_bytes_is_no_change() {
        let mut site = SiteIcons::default();
        assert!(site.set("k".into(), site_icon(b"a")));
        assert!(!site.set("k".into(), site_icon(b"a")));
        assert!(site.set("k".into(), site_icon(b"b")));
    }

    #[test]
    fn essentials_and_pinned_tabs_are_wanted() {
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
        assert_eq!(
            got,
            [
                "https://essential.test/",
                "https://has-icon.test/",
                "https://pinned.test/x"
            ]
        );
    }
}
