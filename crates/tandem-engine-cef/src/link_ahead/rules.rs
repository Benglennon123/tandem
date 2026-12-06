//! Which pages load links ahead, and which links they load. Plain data, no CEF.
//!
//! The page rules run in Rust, before the script goes in. The link rules run in
//! the page, in `ahead.js`, which mirrors [`address`] line for line. See ADR 0062.
//! [`address`] is the tested reference for that script, so only tests call it.

use std::net::{Ipv4Addr, Ipv6Addr};

use tandem_core::acting;
use url::{Host, Url};

/// File types that are not pages. A link to one would fetch a file, maybe a
/// large one, for nothing.
pub(crate) const FILE_TYPES: &[&str] = &[
    "7z", "apk", "avi", "bin", "bz2", "csv", "deb", "dmg", "doc", "docx", "epub", "exe", "flac",
    "gif", "gz", "heic", "ics", "img", "ipa", "iso", "jpeg", "jpg", "json", "key", "m4a", "m4v",
    "mkv", "mov", "mp3", "mp4", "msi", "numbers", "ogg", "pages", "pdf", "pkg", "png", "ppt",
    "pptx", "rar", "rpm", "svg", "tar", "tgz", "torrent", "txt", "vcf", "wav", "webm", "webp",
    "xls", "xlsx", "xml", "xz", "zip",
];

/// Classes a site puts on a link it does not want loaded ahead, as WordPress does.
pub(crate) const OPT_OUT_CLASSES: &[&str] = &["no-prefetch", "no-prerender"];

/// Host suffixes of local networks.
const LOCAL_SUFFIXES: &[&str] = &[".localhost", ".local", ".lan", ".internal", ".home.arpa"];

/// True when a page at `page` may load its links ahead: `http` or `https`, and
/// not on a local network, where routers, printers and dev servers often act
/// on a GET and a round trip is too short for link ahead to help.
pub(crate) fn page_allows(page: &Url) -> bool {
    matches!(page.scheme(), "http" | "https") && page.host().is_some_and(|h| !local(&h))
}

/// True for a host on a local network.
fn local(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            name == "localhost"
                || !name.contains('.')
                || LOCAL_SUFFIXES.iter().any(|s| name.ends_with(s))
        }
        Host::Ipv4(ip) => local_v4(*ip),
        Host::Ipv6(ip) => local_v6(*ip),
    }
}

fn local_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        // Shared address space, as Tailscale uses.
        || (a == 100 && (64..128).contains(&b))
}

fn local_v6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    ip.is_loopback()
        || ip.is_unspecified()
        // Unique local, fc00::/7.
        || (first & 0xfe00) == 0xfc00
        // Link local, fe80::/10.
        || (first & 0xffc0) == 0xfe80
        || ip.to_ipv4_mapped().is_some_and(local_v4)
}

/// A link as the page's script sees it.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Default)]
pub(crate) struct Link<'a> {
    /// The link's address, resolved against the page.
    pub(crate) href: &'a str,
    /// Where it opens: its own `target`, else the page's `<base target>`.
    pub(crate) target: Option<&'a str>,
    /// It has a `download` attribute.
    pub(crate) download: bool,
    /// Its `rel`.
    pub(crate) rel: &'a str,
    /// Its `class`.
    pub(crate) class: &'a str,
    /// Its `data-method` or `data-turbo-method`.
    pub(crate) method: Option<&'a str>,
    /// It has `data-confirm` or `data-turbo-confirm`.
    pub(crate) confirm: bool,
    /// It has an `onclick` attribute.
    pub(crate) onclick: bool,
    /// Its `role`.
    pub(crate) role: Option<&'a str>,
}

/// The address to load ahead for `link` on `page`, without its fragment, or
/// `None` when it must not load ahead.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn address(page: &Url, link: &Link<'_>) -> Option<Url> {
    if link.download || link.confirm || link.onclick {
        return None;
    }
    if link.target.is_some_and(|t| !t.is_empty() && t != "_self") {
        return None;
    }
    if link.role.is_some_and(|r| r.eq_ignore_ascii_case("button")) {
        return None;
    }
    if link.method.is_some_and(|m| !m.eq_ignore_ascii_case("get")) {
        return None;
    }
    let words = |s: &str| {
        s.split_ascii_whitespace()
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>()
    };
    if words(link.rel).iter().any(|w| w == "nofollow") {
        return None;
    }
    if words(link.class)
        .iter()
        .any(|w| OPT_OUT_CLASSES.contains(&w.as_str()))
    {
        return None;
    }
    let mut url = page.join(link.href).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.origin() != page.origin() {
        return None;
    }
    url.set_fragment(None);
    let mut here = page.clone();
    here.set_fragment(None);
    if url == here || file(&url) {
        return None;
    }
    let query = url.query().unwrap_or_default();
    if acting::acts(url.path(), query) || acting::carries_secret(url.path(), query) {
        return None;
    }
    Some(url)
}

/// True when the path names a file that is not a page.
#[cfg_attr(not(test), allow(dead_code))]
fn file(url: &Url) -> bool {
    let last = url.path().rsplit('/').next().unwrap_or_default();
    last.rsplit_once('.')
        .is_some_and(|(_, ext)| FILE_TYPES.contains(&ext.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn ahead(page: &str, href: &str) -> Option<String> {
        let link = Link {
            href,
            ..Link::default()
        };
        address(&url(page), &link).map(String::from)
    }

    const PAGE: &str = "https://news.example.com/front#top";

    #[test]
    fn plain_same_origin_links_load_ahead_without_their_fragment() {
        assert_eq!(
            ahead(PAGE, "/item?id=4242#c1").as_deref(),
            Some("https://news.example.com/item?id=4242")
        );
        assert!(ahead("https://en.wikipedia.org/wiki/Web_browser", "/wiki/Node.js").is_some());
        assert!(ahead("https://docs.python.org/3/", "tutorial/index.html").is_some());
        assert!(ahead(PAGE, "/search?q=rust&page=2").is_some());
    }

    #[test]
    fn other_origins_schemes_and_the_page_itself_do_not() {
        assert_eq!(ahead(PAGE, "https://other.example.com/a"), None);
        assert_eq!(ahead(PAGE, "http://news.example.com/a"), None);
        assert_eq!(ahead(PAGE, "mailto:a@example.com"), None);
        assert_eq!(ahead(PAGE, "javascript:void(0)"), None);
        assert_eq!(ahead(PAGE, "#comments"), None);
        assert_eq!(ahead(PAGE, "/front"), None);
    }

    #[test]
    fn links_that_act_or_carry_a_secret_do_not() {
        for href in [
            "/logout",
            "/vote?id=1&how=up&auth=4f2a",
            "/hide?id=1",
            "/notifications/mark-read",
            "/email/opt-out",
            "/welcome?token=abc",
            "/oauth/authorize?client_id=x",
            "/files/report?X-Amz-Signature=ab12",
            "/posts?_wpnonce=1a2b",
            "/m/Zk3q9XvT2mLp8RwY4bNc",
            "/u/550e8400-e29b-41d4-a716-446655440000",
            "/commit/9fceb02d0ae598e95dc970b74767f19372d61af8",
        ] {
            assert_eq!(ahead(PAGE, href), None, "{href} loaded ahead");
        }
    }

    #[test]
    fn files_do_not_load_ahead() {
        assert_eq!(ahead(PAGE, "/release/tandem.dmg"), None);
        assert_eq!(ahead(PAGE, "/paper.PDF"), None);
        assert!(ahead(PAGE, "/guide.html").is_some());
    }

    #[test]
    fn links_that_say_they_act_or_opt_out_do_not() {
        let page = url(PAGE);
        let base = Link {
            href: "/posts/1",
            ..Link::default()
        };
        assert!(address(&page, &base).is_some());
        let cases = [
            Link {
                download: true,
                ..base.clone()
            },
            Link {
                target: Some("_blank"),
                ..base.clone()
            },
            Link {
                method: Some("delete"),
                ..base.clone()
            },
            Link {
                confirm: true,
                ..base.clone()
            },
            Link {
                onclick: true,
                ..base.clone()
            },
            Link {
                role: Some("Button"),
                ..base.clone()
            },
            Link {
                rel: "external nofollow",
                ..base.clone()
            },
            Link {
                class: "btn no-prefetch",
                ..base.clone()
            },
        ];
        for link in cases {
            assert!(address(&page, &link).is_none(), "{link:?} loaded ahead");
        }
        let fine = [
            Link {
                target: Some("_self"),
                ..base.clone()
            },
            Link {
                method: Some("GET"),
                ..base.clone()
            },
            Link {
                rel: "next",
                ..base.clone()
            },
        ];
        for link in fine {
            assert!(address(&page, &link).is_some(), "{link:?} skipped");
        }
    }

    #[test]
    fn local_and_non_web_pages_load_nothing_ahead() {
        assert!(page_allows(&url("https://en.wikipedia.org/wiki/A")));
        assert!(page_allows(&url("http://example.com/")));
        for page in [
            "http://localhost:3000/",
            "http://app.localhost/",
            "http://127.0.0.1:8080/",
            "http://192.168.1.1/admin",
            "http://10.0.0.5/",
            "http://172.20.1.1/",
            "http://169.254.1.1/",
            "http://100.101.102.103/",
            "http://[::1]/",
            "http://[fd12:3456::1]/",
            "http://[fe80::1]/",
            "http://router/",
            "http://printer.local/",
            "http://nas.home.arpa/",
            "file:///Users/me/a.html",
            "about:blank",
        ] {
            assert!(!page_allows(&url(page)), "{page} allowed");
        }
    }
}
