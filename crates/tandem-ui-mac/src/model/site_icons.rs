//! Site icons for tiles and rows whose page has not reported a favicon yet.
//!
//! An Essential or an imported bookmark is only a URL until the human opens it.
//! `tandem-favicons` fetches its site's icon in the background and caches it by
//! origin, with a second icon for dark tiles when the site has one. This holds
//! the icons that arrived, says which tabs want one, and lists what a tile or
//! row may show, best first: the page's own favicon, then the favicon a page of
//! its site last showed, then its site's icons. `model::icon_fit` picks the one
//! that reads.
//!
//! The favicon an Essential or pinned tab's page shows is kept on disk by
//! origin, so its tile keeps it after the page unloads or tandem relaunches,
//! even for sites that hide their icon behind a sign in.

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
    seen: HashMap<String, Arc<[u8]>>,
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

    /// Stores the favicon a page of an origin last showed. Returns true when it
    /// changed, so the caller keeps it on disk or redraws.
    pub fn set_seen(&mut self, key: String, icon: Arc<[u8]>) -> bool {
        if self.seen.get(&key).is_some_and(|old| *old == icon) {
            return false;
        }
        self.seen.insert(key, icon);
        true
    }

    /// The favicon a page of `url`'s site last showed, if one is kept.
    #[must_use]
    pub fn seen_for(&self, url: &str) -> Option<&Arc<[u8]>> {
        if self.seen.is_empty() {
            return None;
        }
        self.seen.get(&origin_key(url)?)
    }

    /// What a row for a page at `url` with no open tab may show, best first.
    #[must_use]
    pub fn page_candidates(&self, url: &str, dark: bool) -> Vec<Arc<[u8]>> {
        candidates(self.seen_for(url), self.for_url(url), dark)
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
    /// best first: its page's favicon, else the one its site last showed, then
    /// its site's icons. Empty leaves the letter.
    #[must_use]
    pub fn candidates(&self, tab: &Tab, dark: bool) -> Vec<Arc<[u8]>> {
        let page = tab.favicon.as_ref().or_else(|| self.seen_for(&tab.url));
        candidates(page, self.for_url(&tab.url), dark)
    }
}

/// Favicons worth keeping: those of `browser`'s Essentials and pinned tabs whose
/// page reported one, as the tab's URL and the icon.
#[must_use]
pub fn to_keep(browser: &Browser) -> Vec<(&str, &Arc<[u8]>)> {
    kept_tabs(browser)
        .filter_map(|t| Some((t.url.as_str(), t.favicon.as_ref()?)))
        .collect()
}

/// Essentials and pinned tabs on a site with an origin.
fn kept_tabs(browser: &Browser) -> impl Iterator<Item = &Tab> {
    let pinned = browser.spaces().iter().flat_map(|s| s.pinned());
    browser
        .essentials()
        .iter()
        .chain(pinned)
        .filter_map(|id| browser.tab(*id))
        .filter(|t| origin_key(&t.url).is_some())
}

/// Pages whose site icons a window wants: its Essentials and pinned tabs, the
/// ones made by the welcome and imports. Tabs with a favicon of their own are
/// asked too, since the site may have an icon that reads better in the other
/// appearance. Other tabs get theirs from the page as it loads.
#[must_use]
pub fn wanted(browser: &Browser) -> Vec<&str> {
    kept_tabs(browser).map(|t| t.url.as_str()).collect()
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
    fn a_kept_favicon_stands_in_for_an_unloaded_page() {
        let mut site = SiteIcons::default();
        let mut tab = Tab::new("https://calendar.test/r/week", "Calendar");
        assert!(site.set_seen("https_calendar.test".into(), icon(b"seen")));
        assert!(!site.set_seen("https_calendar.test".into(), icon(b"seen")));
        site.set("https_calendar.test".into(), site_icon(b"site"));
        assert_eq!(site.candidates(&tab, true), [icon(b"seen"), icon(b"site")]);
        tab.favicon = Some(icon(b"page"));
        assert_eq!(site.candidates(&tab, true), [icon(b"page"), icon(b"site")]);
        assert_eq!(
            site.page_candidates("https://calendar.test/", false),
            [icon(b"seen"), icon(b"site")]
        );
        assert!(
            site.page_candidates("https://other.test/", false)
                .is_empty()
        );
    }

    #[test]
    fn only_essentials_and_pinned_favicons_are_kept() {
        let mut b = Browser::new("Personal");
        let essential = b.add_essential_page("https://essential.test/", "E");
        let pinned = b.open_tab("https://pinned.test/x", "P");
        b.set_pinned(pinned, true).ok();
        let plain = b.open_tab("https://plain-tab.test/", "T");
        for id in [pinned, plain] {
            b.set_favicon(id, Some(icon(b"x"))).ok();
        }
        let got: Vec<&str> = to_keep(&b).into_iter().map(|(url, _)| url).collect();
        assert_eq!(got, ["https://pinned.test/x"]);
        if let Some(e) = essential {
            b.set_favicon(e, Some(icon(b"e"))).ok();
        }
        assert_eq!(to_keep(&b).len(), 2);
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
