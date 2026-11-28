//! Icon links in a page's HTML head, and which to try first.
//!
//! This is a light scan of `<link>` tags, not a full HTML parse. It only needs
//! `rel`, `href`, `sizes` and `type`, and it stops at the end of the head.

use url::Url;

/// Icon size, in pixels, the chrome wants. A tile is 20 pt, so 40 px on a Retina
/// screen. Asking for a little more keeps it sharp on any scale.
pub const TARGET_PX: u32 = 64;

/// Size assumed for an `apple-touch-icon` that does not say. iOS asks for 180.
const TOUCH_ICON_PX: u32 = 180;

/// One icon a page declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconLink {
    /// Absolute http or https URL of the icon.
    pub url: Url,
    /// Largest side from `sizes`, if it names one.
    pub size: Option<u32>,
    /// True for `apple-touch-icon`, which is large and opaque.
    pub touch: bool,
    /// True for SVG icons, which the chrome does not draw.
    pub svg: bool,
}

/// Icons declared in `html`'s head, in page order, resolved against `page`.
/// Skips links that are not http or https once resolved.
#[must_use]
pub fn icon_links(html: &str, page: &Url) -> Vec<IconLink> {
    let lower = html.to_ascii_lowercase();
    // Icons live in the head. Stop at the body so a huge page is not scanned.
    let end = ["</head", "<body"]
        .iter()
        .filter_map(|m| lower.find(m))
        .min()
        .unwrap_or(lower.len());
    let mut links: Vec<IconLink> = Vec::new();
    let mut rest = 0;
    while let Some(start) = lower[rest..end].find("<link") {
        let start = rest + start;
        let close = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &html[start..close];
        rest = close.min(end);
        let rel = attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        let rels: Vec<&str> = rel.split_ascii_whitespace().collect();
        let touch = rels
            .iter()
            .any(|r| matches!(*r, "apple-touch-icon" | "apple-touch-icon-precomposed"));
        if !touch && !rels.contains(&"icon") {
            continue;
        }
        let Some(url) = attr(tag, "href").and_then(|h| page.join(h.trim()).ok()) else {
            continue;
        };
        if !matches!(url.scheme(), "http" | "https") || links.iter().any(|l| l.url == url) {
            continue;
        }
        let kind = attr(tag, "type").unwrap_or_default().to_ascii_lowercase();
        let svg = kind.contains("svg") || url.path().to_ascii_lowercase().ends_with(".svg");
        let size = attr(tag, "sizes").and_then(largest_size);
        links.push(IconLink {
            size: size.or(touch.then_some(TOUCH_ICON_PX)),
            url,
            touch,
            svg,
        });
    }
    links
}

/// URLs to try for a site icon, best first: declared icons ranked by how sharp
/// they will look at `target` pixels, then `/favicon.ico` on the page's origin.
/// SVG icons are left out.
#[must_use]
pub fn ranked(links: &[IconLink], page: &Url, target: u32) -> Vec<Url> {
    let mut drawable: Vec<&IconLink> = links.iter().filter(|l| !l.svg).collect();
    // Big enough comes first, smallest of those. Then icons of unknown size. Then
    // smaller ones, largest first. The sort is stable, so page order breaks ties.
    drawable.sort_by_key(|l| match l.size {
        Some(s) if s >= target => (0, s),
        None => (1, 0),
        Some(s) => (2, target - s),
    });
    let mut urls: Vec<Url> = drawable.into_iter().map(|l| l.url.clone()).collect();
    if let Ok(ico) = page.join("/favicon.ico")
        && !urls.contains(&ico)
    {
        urls.push(ico);
    }
    urls
}

/// Largest side in a `sizes` value such as `16x16 32x32`. `None` for `any`.
fn largest_size(sizes: &str) -> Option<u32> {
    sizes
        .split_ascii_whitespace()
        .filter_map(|s| {
            let s = s.to_ascii_lowercase();
            let (w, h) = s.split_once('x')?;
            Some(w.parse::<u32>().ok()?.max(h.parse::<u32>().ok()?))
        })
        .max()
}

/// Value of attribute `name` in one tag's text, quoted or not.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let i = from + i;
        from = i + name.len();
        // A whole attribute name: whitespace before it, `=` after it.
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
            _ => {
                let token = value.split_whitespace().next().unwrap_or_default();
                // `href=/a.png/>` ends the tag: its slash closes the tag.
                if token.len() == value.trim_end().len() {
                    token.strip_suffix('/').unwrap_or(token)
                } else {
                    token
                }
            }
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn strings(urls: &[Url]) -> Vec<&str> {
        urls.iter().map(Url::as_str).collect()
    }

    #[test]
    fn finds_icons_and_touch_icons_in_the_head() {
        let html = r#"<html><head><link rel="stylesheet" href="/a.css">
            <LINK REL="shortcut icon" HREF="/fav.ico">
            <link href='https://cdn.test/i.png' rel='icon' sizes="16x16 32x32"/>
            <link rel="apple-touch-icon" href="/touch.png">
            <link rel="mask-icon" href="/mask.svg"></head>
            <body><link rel=icon href=/late.png></body>"#;
        let links = icon_links(html, &page("https://www.site.test/learn"));
        let urls: Vec<&str> = links.iter().map(|l| l.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://www.site.test/fav.ico",
                "https://cdn.test/i.png",
                "https://www.site.test/touch.png",
            ]
        );
        assert_eq!(links[1].size, Some(32));
        assert_eq!(links[2].size, Some(180));
        assert!(links[2].touch);
    }

    #[test]
    fn ranks_the_sharpest_fit_first_and_ends_with_favicon_ico() {
        let html = r#"<link rel=icon href=/16.png sizes=16x16>
            <link rel=icon href=/any.png>
            <link rel=icon href=/v.svg type="image/svg+xml">
            <link rel=icon href=/192.png sizes=192x192>
            <link rel=icon href=/96.png sizes=96x96>
            <link rel=icon href=/32.png sizes=32x32>"#;
        let base = page("https://a.test/x/y");
        let urls = ranked(&icon_links(html, &base), &base, TARGET_PX);
        assert_eq!(
            strings(&urls),
            [
                "https://a.test/96.png",
                "https://a.test/192.png",
                "https://a.test/any.png",
                "https://a.test/32.png",
                "https://a.test/16.png",
                "https://a.test/favicon.ico",
            ]
        );
    }

    #[test]
    fn no_declared_icons_still_tries_favicon_ico() {
        let base = page("http://a.test:8080/deep/page");
        assert_eq!(
            strings(&ranked(&icon_links("<p>hi</p>", &base), &base, TARGET_PX)),
            ["http://a.test:8080/favicon.ico"]
        );
    }

    #[test]
    fn unquoted_values_and_duplicates() {
        let html = "<link rel=icon href=/favicon.ico><link rel=icon href=/favicon.ico/>";
        let base = page("https://a.test/");
        let links = icon_links(html, &base);
        assert_eq!(links.len(), 1);
        assert_eq!(
            strings(&ranked(&links, &base, TARGET_PX)),
            ["https://a.test/favicon.ico"]
        );
    }

    #[test]
    fn skips_data_hrefs_and_data_rel() {
        let html = r#"<link rel=icon href="data:image/png;base64,AAAA">
            <link data-rel="icon" rel="preload" href="/x.png">"#;
        assert!(icon_links(html, &page("https://a.test/")).is_empty());
    }

    #[test]
    fn sizes_parse() {
        assert_eq!(largest_size("16x16 48X48 32x32"), Some(48));
        assert_eq!(largest_size("any"), None);
        assert_eq!(largest_size("120x60"), Some(120));
    }
}
