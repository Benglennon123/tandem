//! The bangs the command bar knows: tandem's own, then DuckDuckGo's list.
//!
//! DuckDuckGo's list ships gzipped in `bangs/ddg-bangs.tsv.gz`, one bang per
//! line. It is unpacked the first time a bang is looked up, and searched as
//! text, so it costs no memory until then and no index after.
//!
//! Credits: the bangs are DuckDuckGo's, <https://duckduckgo.com/bangs>. Keeping
//! the whole list local, so a bang skips the trip through DuckDuckGo, is Theo
//! Browne's idea from unduck, <https://github.com/T3-Content/unduck>.

use std::io::Read;
use std::sync::OnceLock;

use flate2::read::GzDecoder;

/// Where a bang's URL template puts the search.
pub(super) const PLACEHOLDER: &str = "{{{s}}}";

/// DuckDuckGo's bang list. `just bangs` fetches it again.
const DDG: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/bangs/ddg-bangs.tsv.gz"
));

/// DuckDuckGo's own site, for list entries whose URL is a path on it.
const DDG_ORIGIN: &str = "https://duckduckgo.com";

/// One site a bang searches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bang {
    /// What the human types, such as `!gh`. Also the lead row's badge.
    pub badge: &'static str,
    /// The site's name, as the lead row says it.
    pub name: &'static str,
    /// Opened when the bang comes with no search. Empty for none.
    pub(super) home: &'static str,
    /// Search URL. [`PLACEHOLDER`] becomes the encoded search. May be a path
    /// on DuckDuckGo.
    pub(super) search: &'static str,
}

impl Bang {
    /// The home page, or `None` when the list gives no site for it.
    pub(super) fn home_url(&self) -> Option<String> {
        if self.home.is_empty() {
            None
        } else if self.home.starts_with("https://") {
            Some(self.home.to_owned())
        } else {
            Some(format!("https://{}/", self.home))
        }
    }

    /// The search URL template, made absolute.
    pub(super) fn search_template(&self) -> String {
        if self.search.starts_with('/') {
            format!("{DDG_ORIGIN}{}", self.search)
        } else {
            self.search.to_owned()
        }
    }
}

/// tandem's own bangs. They win over a DuckDuckGo bang with the same trigger,
/// so `!rs` is docs.rs, not the RuneScape wiki.
pub const OWN: &[Bang] = &[
    Bang {
        badge: "!g",
        name: "Google",
        home: "https://www.google.com/",
        search: "https://www.google.com/search?q={{{s}}}",
    },
    Bang {
        badge: "!ddg",
        name: "DuckDuckGo",
        home: "https://duckduckgo.com/",
        search: "https://duckduckgo.com/?q={{{s}}}",
    },
    Bang {
        badge: "!kagi",
        name: "Kagi",
        home: "https://kagi.com/",
        search: "https://kagi.com/search?q={{{s}}}",
    },
    Bang {
        badge: "!gh",
        name: "GitHub",
        home: "https://github.com/",
        search: "https://github.com/search?q={{{s}}}",
    },
    Bang {
        badge: "!rs",
        name: "Docs.rs",
        home: "https://docs.rs/",
        search: "https://docs.rs/releases/search?query={{{s}}}",
    },
    Bang {
        badge: "!crates",
        name: "crates.io",
        home: "https://crates.io/",
        search: "https://crates.io/search?q={{{s}}}",
    },
    Bang {
        badge: "!yt",
        name: "YouTube",
        home: "https://www.youtube.com/",
        search: "https://www.youtube.com/results?search_query={{{s}}}",
    },
    Bang {
        badge: "!w",
        name: "Wikipedia",
        home: "https://en.wikipedia.org/",
        search: "https://en.wikipedia.org/w/index.php?search={{{s}}}",
    },
];

/// The bang a word names, if it is one. Case does not matter.
pub(super) fn lookup(word: &str) -> Option<Bang> {
    if word.len() < 2 || !word.starts_with('!') || word.contains(['\t', '\n']) {
        return None;
    }
    if let Some(own) = OWN.iter().find(|b| b.badge.eq_ignore_ascii_case(word)) {
        return Some(*own);
    }
    find_in(ddg_text(), &word.to_ascii_lowercase())
}

/// DuckDuckGo's list as text, unpacked once.
fn ddg_text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let mut text = String::new();
        if let Err(error) = GzDecoder::new(DDG).read_to_string(&mut text) {
            tracing::warn!(%error, "bang list unreadable");
            text.clear();
        }
        text
    })
}

/// The line for `word`, a lowercase bang, in `text`. Each line is the bang,
/// its name, its domain and its URL template, split by tabs.
fn find_in(text: &'static str, word: &str) -> Option<Bang> {
    let start = text.find(&format!("\n{word}\t"))? + 1;
    let mut fields = text[start..].lines().next()?.split('\t');
    Some(Bang {
        badge: fields.next()?,
        name: fields.next()?,
        home: fields.next()?,
        search: fields.next()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_unpacks_and_has_thousands_of_bangs() {
        let text = ddg_text();
        assert!(text.starts_with("# Source: "));
        assert!(text.lines().filter(|l| !l.starts_with('#')).count() > 10_000);
    }

    #[test]
    fn every_list_line_has_four_fields_and_a_placeholder() {
        for line in ddg_text().lines().filter(|l| !l.starts_with('#')) {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), 4, "{line}");
            assert!(fields[3].contains(PLACEHOLDER), "{line}");
            assert_eq!(fields[0], fields[0].to_ascii_lowercase(), "{line}");
            assert!(fields[0].starts_with('!'), "{line}");
        }
    }

    #[test]
    fn list_bangs_are_found() {
        let npm = lookup("!npm").expect("npm");
        assert_eq!(npm.badge, "!npm");
        assert_eq!(npm.name, "npm");
        assert_eq!(npm.home_url().as_deref(), Some("https://www.npmjs.com/"));
        assert_eq!(lookup("!NPM"), Some(npm));
    }

    #[test]
    fn own_bangs_win_over_the_list() {
        assert_eq!(lookup("!rs").expect("rs").name, "Docs.rs");
    }

    #[test]
    fn non_bangs_are_not_found() {
        assert_eq!(lookup("npm"), None);
        assert_eq!(lookup("!"), None);
        assert_eq!(lookup("!no-such-bang-anywhere"), None);
        assert_eq!(lookup("!a\tb"), None);
    }

    #[test]
    fn a_path_on_duckduckgo_is_made_absolute() {
        let bang = Bang {
            badge: "!x",
            name: "X",
            home: "",
            search: "/?q={{{s}}}+site:example.com",
        };
        assert_eq!(
            bang.search_template(),
            "https://duckduckgo.com/?q={{{s}}}+site:example.com"
        );
        assert_eq!(bang.home_url(), None);
    }
}
