//! Search bangs: `!gh tandem` searches GitHub, not the default engine.
//!
//! A bang is one word that starts with `!`, at the start or the end of the
//! input. The rest is the search. A bang alone opens the site's home page.
//! tandem knows its own few, and DuckDuckGo's whole list, all resolved here
//! with no round trip through DuckDuckGo.

mod table;

use url::form_urlencoded;

pub use table::{Bang, OWN};
use table::{PLACEHOLDER, lookup};

/// Input with a known bang in it.
#[derive(Debug, PartialEq, Eq)]
pub struct BangQuery {
    /// The site to search.
    pub bang: Bang,
    /// The search, without the bang. May be empty.
    pub terms: String,
}

impl BangQuery {
    /// The URL to load: the site's search, or its home page for no search.
    #[must_use]
    pub fn url(&self) -> String {
        if self.terms.is_empty()
            && let Some(home) = self.bang.home_url()
        {
            return home;
        }
        let template = self.bang.search_template();
        // Keep `/` readable, so `!ghr t3dotgg/unduck` opens that repository.
        let mut encoded = form_urlencoded::byte_serialize(self.terms.as_bytes())
            .collect::<String>()
            .replace("%2F", "/");
        // `+` means a space only in a query. In a path it is a plus sign.
        let in_query = template
            .find(PLACEHOLDER)
            .is_some_and(|at| template[..at].contains('?'));
        if !in_query {
            encoded = encoded.replace('+', "%20");
        }
        template.replace(PLACEHOLDER, &encoded)
    }
}

/// Finds a known bang at the start or end of `input`. Unknown bangs, and a `!`
/// in the middle of a search, are left as plain text.
#[must_use]
pub fn parse(input: &str) -> Option<BangQuery> {
    let words: Vec<&str> = input.split_whitespace().collect();
    let (first, last) = (words.first()?, words.last()?);
    let (bang, rest) = if let Some(bang) = lookup(first) {
        (bang, &words[1..])
    } else {
        (lookup(last)?, &words[..words.len() - 1])
    };
    Some(BangQuery {
        bang,
        terms: rest.join(" "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(input: &str) -> Option<String> {
        parse(input).map(|q| q.url())
    }

    #[test]
    fn a_leading_bang_searches_its_site() {
        assert_eq!(
            url("!gh tandem browser").as_deref(),
            Some("https://github.com/search?q=tandem+browser")
        );
        assert_eq!(
            url("!rs serde").as_deref(),
            Some("https://docs.rs/releases/search?query=serde")
        );
    }

    #[test]
    fn a_trailing_bang_works_too() {
        let q = parse("rust book !yt").expect("bang");
        assert_eq!(q.bang.name, "YouTube");
        assert_eq!(q.terms, "rust book");
        assert_eq!(q.bang.badge, "!yt");
    }

    #[test]
    fn every_bang_parses_and_has_its_badge() {
        for bang in OWN {
            let q = parse(&format!("{} x", bang.badge)).expect("bang");
            assert_eq!(q.bang, *bang);
            assert!(bang.badge.starts_with('!'));
            assert!(q.url().starts_with("https://"));
        }
    }

    #[test]
    fn a_bang_alone_opens_the_home_page() {
        assert_eq!(url("!w").as_deref(), Some("https://en.wikipedia.org/"));
        assert_eq!(url("  !KAGI  ").as_deref(), Some("https://kagi.com/"));
    }

    #[test]
    fn searches_are_encoded() {
        assert_eq!(
            url("!g a&b=c").as_deref(),
            Some("https://www.google.com/search?q=a%26b%3Dc")
        );
    }

    #[test]
    fn duckduckgo_bangs_work() {
        assert_eq!(
            url("!npm left pad").as_deref(),
            Some("https://www.npmjs.com/search?q=left+pad")
        );
        assert_eq!(url("!npm").as_deref(), Some("https://www.npmjs.com/"));
    }

    #[test]
    fn slashes_stay_readable() {
        assert_eq!(
            url("!ghr t3dotgg/unduck").as_deref(),
            Some("https://github.com/t3dotgg/unduck")
        );
    }

    #[test]
    fn a_search_in_a_path_uses_percent_spaces() {
        let q = BangQuery {
            bang: Bang {
                badge: "!x",
                name: "X",
                home: "",
                search: "https://example.com/wiki/{{{s}}}",
            },
            terms: "a b+c".to_owned(),
        };
        assert_eq!(q.url(), "https://example.com/wiki/a%20b%2Bc");
    }

    #[test]
    fn unknown_or_inner_bangs_are_plain_text() {
        assert_eq!(parse("!nope rust"), None);
        assert_eq!(parse("rust !gh lang"), None);
        assert_eq!(parse("hello!"), None);
        assert_eq!(parse("!"), None);
        assert_eq!(parse(""), None);
    }
}
