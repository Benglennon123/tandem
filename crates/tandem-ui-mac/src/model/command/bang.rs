//! Search bangs: `!gh tandem` searches GitHub, not the default engine.
//!
//! A bang is one word that starts with `!`, at the start or the end of the
//! input. The rest is the search. A bang alone opens the site's home page.

use url::form_urlencoded;

/// One site a bang searches.
#[derive(Debug, PartialEq, Eq)]
pub struct Bang {
    /// What the human types, such as `!gh`. Also the lead row's badge.
    pub badge: &'static str,
    /// The site's name, as the lead row says it.
    pub name: &'static str,
    /// Opened when the bang comes with no search.
    home: &'static str,
    /// Search URL. `{q}` becomes the encoded search.
    search: &'static str,
}

/// Every bang the command bar knows.
pub const BANGS: &[Bang] = &[
    Bang {
        badge: "!g",
        name: "Google",
        home: "https://www.google.com/",
        search: "https://www.google.com/search?q={q}",
    },
    Bang {
        badge: "!ddg",
        name: "DuckDuckGo",
        home: "https://duckduckgo.com/",
        search: "https://duckduckgo.com/?q={q}",
    },
    Bang {
        badge: "!kagi",
        name: "Kagi",
        home: "https://kagi.com/",
        search: "https://kagi.com/search?q={q}",
    },
    Bang {
        badge: "!gh",
        name: "GitHub",
        home: "https://github.com/",
        search: "https://github.com/search?q={q}",
    },
    Bang {
        badge: "!rs",
        name: "Docs.rs",
        home: "https://docs.rs/",
        search: "https://docs.rs/releases/search?query={q}",
    },
    Bang {
        badge: "!crates",
        name: "crates.io",
        home: "https://crates.io/",
        search: "https://crates.io/search?q={q}",
    },
    Bang {
        badge: "!yt",
        name: "YouTube",
        home: "https://www.youtube.com/",
        search: "https://www.youtube.com/results?search_query={q}",
    },
    Bang {
        badge: "!w",
        name: "Wikipedia",
        home: "https://en.wikipedia.org/",
        search: "https://en.wikipedia.org/w/index.php?search={q}",
    },
];

/// Input with a known bang in it.
#[derive(Debug, PartialEq, Eq)]
pub struct BangQuery {
    /// The site to search.
    pub bang: &'static Bang,
    /// The search, without the bang. May be empty.
    pub terms: String,
}

impl BangQuery {
    /// The URL to load: the site's search, or its home page for no search.
    #[must_use]
    pub fn url(&self) -> String {
        if self.terms.is_empty() {
            return self.bang.home.to_owned();
        }
        let encoded: String = form_urlencoded::byte_serialize(self.terms.as_bytes()).collect();
        self.bang.search.replace("{q}", &encoded)
    }
}

/// The bang a word names, if it is one. Case does not matter.
fn lookup(word: &str) -> Option<&'static Bang> {
    BANGS.iter().find(|b| b.badge.eq_ignore_ascii_case(word))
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
        for bang in BANGS {
            let q = parse(&format!("{} x", bang.badge)).expect("bang");
            assert_eq!(q.bang, bang);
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
    fn unknown_or_inner_bangs_are_plain_text() {
        assert_eq!(parse("!nope rust"), None);
        assert_eq!(parse("rust !gh lang"), None);
        assert_eq!(parse("hello!"), None);
        assert_eq!(parse("!"), None);
        assert_eq!(parse(""), None);
    }
}
