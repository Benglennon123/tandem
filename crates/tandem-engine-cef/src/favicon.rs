//! Finds a page's favicon URLs in its HTML.
//!
//! CEF does not always report the icons a page declares, so the embedder reads
//! them from the page source. This is a light scan of `<link>` tags, not a full
//! HTML parse: it only needs `rel` and `href`.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use url::Url;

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

    #[test]
    fn non_web_pages_have_none() {
        assert!(candidates("<link rel=icon href=/a.png>", "about:blank").is_empty());
        assert!(candidates("", "file:///tmp/a.html").is_empty());
    }
}
