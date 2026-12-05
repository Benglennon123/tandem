//! Finds a page's favicon URLs in its HTML, and keeps track of which ones a
//! tab is fetching.
//!
//! CEF does not always report the icons a page declares, so the embedder reads
//! them from the page source. This is a light scan of `<link>` tags, not a full
//! HTML parse: it only needs `rel` and `href`.
//!
//! [`IconRequest`] holds the URLs being fetched for the page showing now. A
//! download whose URLs are no longer the request's is stale and dropped. A
//! single-page app's own URL changes, through `history.pushState`, keep the
//! request, so its icon still lands. A new document or another site drops it.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use url::Url;

/// The favicon URLs a tab is fetching, and the page they were found for.
#[derive(Debug, Default)]
pub(crate) struct IconRequest {
    /// The page's origin, as `scheme://host:port`.
    origin: Option<String>,
    /// The icon URLs, best first. Empty until the page reports some or loads.
    urls: Vec<String>,
}

impl IconRequest {
    /// Fetches `urls` for `page` from now on. Downloads for older URLs go stale.
    pub(crate) fn set(&mut self, page: &str, urls: Vec<String>) {
        self.origin = origin(page);
        self.urls = urls;
    }

    /// Whether no icon URLs are known for the page showing now.
    pub(crate) fn is_empty(&self) -> bool {
        self.urls.is_empty()
    }

    /// Whether a download for `urls` is still wanted.
    pub(crate) fn is_current(&self, urls: &[String]) -> bool {
        !self.urls.is_empty() && self.urls == urls
    }

    /// The tab's address changed to `url`. A move within the same origin, as a
    /// single-page app makes with `history.pushState`, keeps the page's icons.
    /// Another origin drops them.
    pub(crate) fn address_changed(&mut self, url: &str) {
        if self.origin.is_none() || self.origin != origin(url) {
            self.clear();
        }
    }

    /// A new document started. Its icons are its own to report.
    pub(crate) fn new_document(&mut self) {
        self.clear();
    }

    fn clear(&mut self) {
        self.origin = None;
        self.urls.clear();
    }
}

/// `url`'s origin as `scheme://host:port`, for http and https only.
fn origin(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

/// Whether `a` and `b` are web pages on the same origin.
pub(crate) fn same_origin(a: &str, b: &str) -> bool {
    origin(a).is_some_and(|o| origin(b).as_ref() == Some(&o))
}

/// Icon URLs a page declares with `<link rel="icon">` and similar, in page order,
/// resolved against `page`. Ends with `/favicon.ico` on the page's origin.
/// Empty for pages that are not http or https.
#[must_use]
pub(crate) fn candidates(html: &str, page: &str) -> Vec<String> {
    let Ok(base) = Url::parse(page) else {
        return Vec::new();
    };
    if !matches!(base.scheme(), "http" | "https") {
        return Vec::new();
    }
    let mut urls: Vec<String> = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut rest = 0;
    while let Some(start) = lower[rest..].find("<link") {
        let start = rest + start;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &html[start..end];
        rest = end;
        let rel = attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        if !rel.split_ascii_whitespace().any(|r| r == "icon") {
            continue;
        }
        if let Some(url) = attr(tag, "href").and_then(|h| base.join(h.trim()).ok()) {
            let url = String::from(url);
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
    }
    if let Ok(ico) = base.join("/favicon.ico") {
        let ico = String::from(ico);
        if !urls.contains(&ico) {
            urls.push(ico);
        }
    }
    urls
}

/// Value of attribute `name` in one tag's text, quoted or not.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let i = from + i;
        from = i + name.len();
        // Must be a whole attribute name: preceded by whitespace, followed by `=`.
        let before = lower[..i].chars().next_back();
        if !before.is_some_and(char::is_whitespace) {
            continue;
        }
        let after = lower[from..].trim_start();
        let Some(value) = after.strip_prefix('=') else {
            continue;
        };
        let offset = tag.len() - value.len();
        let value = tag[offset..].trim_start();
        return Some(match value.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let inner = &value[1..];
                inner.find(q).map_or(inner, |e| &inner[..e])
            }
            _ => value.split_whitespace().next().unwrap_or_default(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_declared_icons_then_default() {
        let html = r#"<head><link rel="stylesheet" href="/a.css">
            <LINK REL="shortcut icon" HREF="/static/fav.svg">
            <link href='https://cdn.test/i.png' rel='icon' sizes="32x32"/></head>"#;
        assert_eq!(
            candidates(html, "https://www.rust-lang.org/learn"),
            [
                "https://www.rust-lang.org/static/fav.svg",
                "https://cdn.test/i.png",
                "https://www.rust-lang.org/favicon.ico",
            ]
        );
    }

    #[test]
    fn ignores_apple_touch_icon_and_data_rel() {
        let html = r#"<link rel="apple-touch-icon" href="/t.png"><link data-rel="icon" rel="preload" href="/x.png">"#;
        assert_eq!(
            candidates(html, "http://a.test/"),
            ["http://a.test/favicon.ico"]
        );
    }

    #[test]
    fn unquoted_href_and_no_duplicates() {
        let html = "<link rel=icon href=/favicon.ico>";
        assert_eq!(
            candidates(html, "https://a.test/x"),
            ["https://a.test/favicon.ico"]
        );
    }

    fn request(page: &str) -> IconRequest {
        let mut r = IconRequest::default();
        r.set(page, candidates("<link rel=icon href=/i.png>", page));
        r
    }

    #[test]
    fn pushstate_keeps_the_icon_being_fetched() {
        // dash.cloudflare.com moves to /<account>/<zone> after load, while the
        // icon is still downloading. That download must still land.
        let mut r = request("https://dash.cloudflare.com/");
        let urls = r.urls.clone();
        r.address_changed("https://dash.cloudflare.com/abc123/tandem-browser.com");
        assert!(r.is_current(&urls));
        assert!(!r.is_empty());
    }

    #[test]
    fn another_site_drops_the_icon() {
        let mut r = request("https://dash.cloudflare.com/");
        let urls = r.urls.clone();
        r.address_changed("https://github.com/");
        assert!(!r.is_current(&urls));
        assert!(r.is_empty());
        // Same host, other scheme or port, is another origin too.
        let mut r = request("https://a.test/");
        r.address_changed("http://a.test/");
        assert!(r.is_empty());
        let mut r = request("https://a.test/");
        r.address_changed("https://a.test:8443/");
        assert!(r.is_empty());
    }

    #[test]
    fn a_new_document_drops_the_icon() {
        let mut r = request("https://a.test/");
        let urls = r.urls.clone();
        r.new_document();
        assert!(!r.is_current(&urls));
        // With nothing being fetched, an address change has nothing to keep.
        r.address_changed("https://a.test/x");
        assert!(r.is_empty());
    }

    #[test]
    fn newer_urls_make_older_downloads_stale() {
        let mut r = request("https://a.test/");
        let old = r.urls.clone();
        r.set("https://a.test/", vec!["https://a.test/new.svg".into()]);
        assert!(!r.is_current(&old));
        assert!(!r.is_current(&[]));
    }

    #[test]
    fn same_origin_ignores_path_and_query() {
        assert!(same_origin("https://a.test/x?q=1", "https://a.test/y#z"));
        assert!(!same_origin("https://a.test/", "https://b.a.test/"));
        assert!(!same_origin("about:blank", "about:blank"));
    }

    #[test]
    fn non_web_pages_have_none() {
        assert!(candidates("<link rel=icon href=/a.png>", "about:blank").is_empty());
        assert!(candidates("", "file:///tmp/a.html").is_empty());
    }
}
