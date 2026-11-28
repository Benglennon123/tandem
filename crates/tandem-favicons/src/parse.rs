//! Icon links in a page's HTML head, and which to try first.
//!
//! This is a light scan of `<link>` tags, not a full HTML parse. It only needs
//! `rel`, `href`, `sizes`, `type`, `media` and `data-base-href`, and it stops at
//! the end of the head.
//!
//! An icon declared for `(prefers-color-scheme: dark)` is the site's dark mode
//! icon. GitHub names its dark icon by convention instead: a link with
//! `data-base-href` has a sibling at `<base>-dark.png`, which its own script
//! swaps in on dark pages. That sibling is offered as a dark icon too.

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
    /// The appearance it is declared for.
    pub scheme: Scheme,
}

/// The appearance an icon is meant for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// Either.
    Any,
    /// Light pages, from `media="(prefers-color-scheme: light)"`.
    Light,
    /// Dark pages, from `media="(prefers-color-scheme: dark)"`.
    Dark,
}

impl Scheme {
    /// The scheme a `media` attribute names. `Any` when it names none.
    #[must_use]
    pub fn of_media(media: &str) -> Self {
        let media = media.to_ascii_lowercase();
        let Some(at) = media.find("prefers-color-scheme") else {
            return Self::Any;
        };
        let value = media[at..].split([')', ',']).next().unwrap_or_default();
        if value.contains("dark") {
            Self::Dark
        } else if value.contains("light") {
            Self::Light
        } else {
            Self::Any
        }
    }
}

/// An icon URL to try, and the appearance it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Absolute http or https URL.
    pub url: Url,
    /// The appearance it is declared for.
    pub scheme: Scheme,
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
        let size = size.or(touch.then_some(TOUCH_ICON_PX));
        let scheme = attr(tag, "media").map_or(Scheme::Any, Scheme::of_media);
        let dark_sibling = attr(tag, "data-base-href")
            .and_then(|base| page.join(&format!("{}-dark.png", base.trim())).ok())
            .filter(|u| matches!(u.scheme(), "http" | "https"));
        links.push(IconLink {
            size,
            url,
            touch,
            svg,
            scheme,
        });
        if let Some(url) = dark_sibling
            && !links.iter().any(|l| l.url == url)
        {
            links.push(IconLink {
                url,
                size,
                touch,
                svg: false,
                scheme: Scheme::Dark,
            });
        }
    }
    links
}

/// Icons to try for a site, best first: declared icons ranked by how sharp they
/// will look at `target` pixels, then `/favicon.ico` on the page's origin. SVG
/// icons are left out.
#[must_use]
pub fn ranked(links: &[IconLink], page: &Url, target: u32) -> Vec<Candidate> {
    let mut drawable: Vec<&IconLink> = links.iter().filter(|l| !l.svg).collect();
    // Big enough comes first, smallest of those. Then icons of unknown size. Then
    // smaller ones, largest first. The sort is stable, so page order breaks ties.
    drawable.sort_by_key(|l| match l.size {
        Some(s) if s >= target => (0, s),
        None => (1, 0),
        Some(s) => (2, target - s),
    });
    let mut out: Vec<Candidate> = drawable
        .into_iter()
        .map(|l| Candidate {
            url: l.url.clone(),
            scheme: l.scheme,
        })
        .collect();
    if let Ok(ico) = page.join("/favicon.ico") {
        push_any(&mut out, ico);
    }
    out
}

/// Adds `url` for either appearance, unless it is already there.
pub fn push_any(candidates: &mut Vec<Candidate>, url: Url) {
    if !candidates.iter().any(|c| c.url == url) {
        candidates.push(Candidate {
            url,
            scheme: Scheme::Any,
        });
    }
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

    fn strings(candidates: &[Candidate]) -> Vec<&str> {
        candidates.iter().map(|c| c.url.as_str()).collect()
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
    fn dark_mode_icons_are_marked() {
        let html = r#"<link rel=icon href=/light.png media="(prefers-color-scheme: light)">
            <link rel=icon href=/dark.png media="(prefers-color-scheme:dark)">
            <link rel=icon href=/any.png media="screen">"#;
        let base = page("https://a.test/");
        let schemes: Vec<Scheme> = ranked(&icon_links(html, &base), &base, TARGET_PX)
            .iter()
            .map(|c| c.scheme)
            .collect();
        assert_eq!(
            schemes,
            [Scheme::Light, Scheme::Dark, Scheme::Any, Scheme::Any]
        );
    }

    #[test]
    fn a_base_href_offers_its_dark_sibling() {
        // GitHub's head, as served.
        let html = r#"<link rel="alternate icon" class="js-site-favicon" type="image/png" href="https://github.githubassets.com/favicons/favicon.png">
            <link rel="icon" class="js-site-favicon" type="image/svg+xml" href="https://github.githubassets.com/favicons/favicon.svg" data-base-href="https://github.githubassets.com/favicons/favicon">"#;
        let base = page("https://github.com/");
        let got = ranked(&icon_links(html, &base), &base, TARGET_PX);
        let pairs: Vec<(&str, Scheme)> = got.iter().map(|c| (c.url.as_str(), c.scheme)).collect();
        assert_eq!(
            pairs,
            [
                (
                    "https://github.githubassets.com/favicons/favicon.png",
                    Scheme::Any
                ),
                (
                    "https://github.githubassets.com/favicons/favicon-dark.png",
                    Scheme::Dark
                ),
                ("https://github.com/favicon.ico", Scheme::Any),
            ]
        );
    }

    #[test]
    fn sizes_parse() {
        assert_eq!(largest_size("16x16 48X48 32x32"), Some(48));
        assert_eq!(largest_size("any"), None);
        assert_eq!(largest_size("120x60"), Some(120));
    }
}
