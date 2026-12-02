//! Which site a recipe belongs to, and paths relative to the current page.
//!
//! A site is an origin: scheme, host and port. Paths are not part of it, since they
//! often hold IDs that change from one visit to the next. The origin helpers live in
//! [`tandem_core::site`], since tailors use them too.

use url::Url;

pub use tandem_core::site::{holds, of, slug};

/// File extensions that make a bare name, such as `page-2.html`, a path and not a
/// host.
const FILE_EXTENSIONS: &[&str] = &[
    "html", "htm", "php", "asp", "aspx", "jsp", "cgi", "json", "txt", "xml", "csv", "pdf",
];

/// Whether `target` is a path relative to the current page: it starts with `/`, `./`,
/// `../`, `?` or `#`, or it is a bare name with no scheme whose first part is a file,
/// such as `page-2.html`, or has no dot, such as `orders/2`. Anything else is a URL,
/// and one with no scheme gets `https://`.
#[must_use]
pub fn is_relative(target: &str) -> bool {
    let t = target.trim_start();
    if (t.starts_with('/') && !t.starts_with("//"))
        || t.starts_with("./")
        || t.starts_with("../")
        || t.starts_with('?')
        || t.starts_with('#')
    {
        return true;
    }
    if t.is_empty() || t.contains("://") || t.starts_with("//") {
        return false;
    }
    let first = t.split(['/', '?', '#']).next().unwrap_or_default();
    if first.contains(':') || first.eq_ignore_ascii_case("localhost") {
        return false;
    }
    match first.rsplit_once('.') {
        None => true,
        Some((_, ext)) => {
            !t[first.len()..].starts_with('/')
                && FILE_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e))
        }
    }
}

/// `target` resolved against `base`, when `target` is relative. `None` when it is not,
/// or `base` is not a URL.
#[must_use]
pub fn resolve(base: &str, target: &str) -> Option<String> {
    if !is_relative(target) {
        return None;
    }
    let base = Url::parse(base).ok()?;
    base.join(target.trim_start()).ok().map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_file_name_is_a_path() {
        let base = "http://127.0.0.1:8740/r/abc/chore/orders/page-1.html";
        assert_eq!(
            resolve(base, "page-2.html").as_deref(),
            Some("http://127.0.0.1:8740/r/abc/chore/orders/page-2.html")
        );
        assert_eq!(
            resolve(base, "edit?id=4").as_deref(),
            Some("http://127.0.0.1:8740/r/abc/chore/orders/edit?id=4")
        );
        for url in [
            "example.com",
            "example.com/page.html",
            "news.ycombinator.com",
            "example.md",
            "localhost:3000/x",
            "localhost",
            "https://a.com",
        ] {
            assert!(!is_relative(url), "{url}");
        }
    }

    #[test]
    fn relative_paths_resolve_against_the_page() {
        let page = "http://127.0.0.1:8740/r/abc/chore/orders/page-1.html";
        assert_eq!(
            resolve(page, "./page-2.html").as_deref(),
            Some("http://127.0.0.1:8740/r/abc/chore/orders/page-2.html")
        );
        assert_eq!(
            resolve(page, "../list/").as_deref(),
            Some("http://127.0.0.1:8740/r/abc/chore/list/")
        );
        assert_eq!(
            resolve(page, "?page=3").as_deref(),
            Some("http://127.0.0.1:8740/r/abc/chore/orders/page-1.html?page=3")
        );
        assert_eq!(resolve(page, "example.com"), None);
        assert_eq!(resolve(page, "//evil.com/x"), None);
        assert!(!is_relative("https://a.com/"));
    }
}
