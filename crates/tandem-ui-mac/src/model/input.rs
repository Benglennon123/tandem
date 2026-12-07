//! Turns what the human typed in the command bar into a URL.

use tandem_settings::SearchEngine;
use url::Url;

/// Schemes accepted as typed, without adding `https://`.
///
/// `chrome` opens the browser's own pages, such as `chrome://webrtc-internals`. Only
/// the human reaches them. Agents never load, take or read one. See ADR 0066.
const SCHEMES: &[&str] = &[
    "http",
    "https",
    "file",
    "about",
    "data",
    "mailto",
    "view-source",
    "chrome",
];

/// True when `url`, in one of [`SCHEMES`], is whole enough to load. A `chrome:`
/// address needs a page name, so `chrome: tips` stays a search.
fn loadable(url: &Url) -> bool {
    url.scheme() != "chrome" || url.host_str().is_some_and(|h| !h.is_empty())
}

/// What typed input turned into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    /// The input was a URL or host.
    Url,
    /// The input was free text, sent to the search engine.
    Search,
}

/// Typed input and the URL to load for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interpreted {
    /// URL or search.
    pub kind: InputKind,
    /// URL to load.
    pub url: String,
}

fn looks_like_host(input: &str) -> bool {
    if input.chars().any(char::is_whitespace) {
        return false;
    }
    let host = input
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    if name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    match name.rsplit_once('.') {
        Some((head, tld)) => {
            !head.is_empty() && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())
        }
        None => false,
    }
}

/// The search URL for a query with the default engine, without checking whether the
/// query looks like a URL.
#[must_use]
pub fn search_url(query: &str) -> String {
    SearchEngine::default().search_url(query.trim())
}

/// Decides whether input is a URL or a search, and builds the URL to load. Searches go
/// to the default engine.
#[must_use]
pub fn interpret(input: &str) -> Interpreted {
    interpret_with(input, &SearchEngine::default())
}

/// Like [`interpret`], sending searches to `engine`.
#[must_use]
pub fn interpret_with(input: &str, engine: &SearchEngine) -> Interpreted {
    let input = input.trim();
    if let Ok(url) = Url::parse(input)
        && SCHEMES.contains(&url.scheme())
        && loadable(&url)
    {
        return Interpreted {
            kind: InputKind::Url,
            url: url.into(),
        };
    }
    if looks_like_host(input) {
        let local = input.starts_with("localhost") || input.starts_with("127.");
        let scheme = if local { "http" } else { "https" };
        if let Ok(url) = Url::parse(&format!("{scheme}://{input}")) {
            return Interpreted {
                kind: InputKind::Url,
                url: url.into(),
            };
        }
    }
    Interpreted {
        kind: InputKind::Search,
        url: engine.search_url(input),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(input: &str) -> String {
        let i = interpret(input);
        assert_eq!(i.kind, InputKind::Url, "{input}");
        i.url
    }

    #[test]
    fn full_urls_pass_through() {
        assert_eq!(
            url("https://example.com/a?b=1"),
            "https://example.com/a?b=1"
        );
        assert_eq!(url("about:blank"), "about:blank");
    }

    #[test]
    fn browser_pages_open() {
        assert_eq!(
            url("chrome://webrtc-internals"),
            "chrome://webrtc-internals"
        );
        assert_eq!(url("  chrome://gpu/  "), "chrome://gpu/");
        assert_eq!(url("CHROME://version"), "chrome://version");
        assert_eq!(url("chrome://crash"), "chrome://crash");
        assert_eq!(
            url("view-source:chrome://version"),
            "view-source:chrome://version"
        );
    }

    #[test]
    fn a_chrome_scheme_without_a_page_is_a_search() {
        assert_eq!(interpret("chrome:").kind, InputKind::Search);
        assert_eq!(interpret("chrome://").kind, InputKind::Search);
        assert_eq!(interpret("chrome:tips").kind, InputKind::Search);
        assert_eq!(interpret("chrome tips").kind, InputKind::Search);
    }

    #[test]
    fn hosts_get_https() {
        assert_eq!(url("example.com"), "https://example.com/");
        assert_eq!(url("docs.rs/objc2"), "https://docs.rs/objc2");
        assert_eq!(url("  github.com  "), "https://github.com/");
    }

    #[test]
    fn local_hosts_get_http() {
        assert_eq!(url("localhost:3000"), "http://localhost:3000/");
        assert_eq!(url("127.0.0.1:8080/x"), "http://127.0.0.1:8080/x");
    }

    #[test]
    fn text_becomes_a_search() {
        let i = interpret("rust objc2 appkit");
        assert_eq!(i.kind, InputKind::Search);
        assert_eq!(i.url, "https://www.google.com/search?q=rust+objc2+appkit");
        assert_eq!(interpret("hello").kind, InputKind::Search);
        assert_eq!(interpret("v1.2").kind, InputKind::Search);
        assert_eq!(interpret("e.g. this").kind, InputKind::Search);
    }

    #[test]
    fn searches_go_to_the_chosen_engine() {
        let i = interpret_with("tandem browser", &SearchEngine::DuckDuckGo);
        assert_eq!(i.kind, InputKind::Search);
        assert_eq!(i.url, "https://duckduckgo.com/?q=tandem+browser");
        let custom = SearchEngine::Custom {
            template: "https://search.test/?s=%s".to_owned(),
        };
        assert_eq!(
            interpret_with("a b", &custom).url,
            "https://search.test/?s=a+b"
        );
        // URLs are never searched.
        assert_eq!(
            interpret_with("example.com", &SearchEngine::Kagi).kind,
            InputKind::Url
        );
    }
}
