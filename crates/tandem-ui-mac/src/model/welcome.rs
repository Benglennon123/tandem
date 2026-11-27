//! The first-run welcome: its steps, their words, and which Essentials to suggest.
//!
//! The welcome walks through import, Essentials, search and the default browser,
//! one step at a time. It shows once. Essentials are suggested from history, which
//! holds what the import brought in, so the suggestions are the human's own sites.

use std::collections::{HashMap, HashSet};

use tandem_history::HistoryEntry;

/// Most Essentials the welcome suggests.
pub const MAX_SUGGESTIONS: usize = 8;
/// How many of the suggestions start ticked.
pub const PRESELECTED: usize = 4;

/// One step of the welcome, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeStep {
    /// The greeting.
    Hello,
    /// Import from other browsers.
    Import,
    /// Pick Essentials from history.
    Essentials,
    /// Pick a search engine.
    Search,
    /// Make tandem the default browser.
    DefaultBrowser,
}

impl WelcomeStep {
    /// Every step, in order.
    pub const ALL: [Self; 5] = [
        Self::Hello,
        Self::Import,
        Self::Essentials,
        Self::Search,
        Self::DefaultBrowser,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// The step after this one, or `None` on the last.
    #[must_use]
    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    /// The step before this one, or `None` on the first.
    #[must_use]
    pub fn back(self) -> Option<Self> {
        self.index().checked_sub(1).map(|i| Self::ALL[i])
    }

    /// The large serif line at the top.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Hello => "Welcome to tandem",
            Self::Import => "Bring your browsing with you",
            Self::Essentials => "Pick your Essentials",
            Self::Search => "Choose how you search",
            Self::DefaultBrowser => "Make tandem yours",
        }
    }

    /// The line under the title.
    #[must_use]
    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Hello => {
                "Your browser, with your agents riding along. A few quick choices and you are set."
            }
            Self::Import => "Your folders land in the sidebar and your sites in the command bar.",
            Self::Essentials => {
                "The sites you use most, kept at the top of every space. These come from your history."
            }
            Self::Search => "You can change this any time in Settings.",
            Self::DefaultBrowser => "Open links from other apps here, in a new tab.",
        }
    }

    /// The title of the button that moves on.
    #[must_use]
    pub fn next_label(self) -> &'static str {
        match self {
            Self::Hello => "Get started",
            Self::DefaultBrowser => "Start browsing",
            _ => "Continue",
        }
    }

    /// Where this step sits, as "2 of 5". Empty on the greeting.
    #[must_use]
    pub fn progress(self) -> String {
        match self {
            Self::Hello => String::new(),
            _ => format!("{} of {}", self.index(), Self::ALL.len() - 1),
        }
    }
}

/// Shown on the Essentials step when history has nothing to suggest.
pub const NO_SUGGESTIONS: &str =
    "Nothing to suggest yet. You can add Essentials later from any tab's menu.";

/// A site the welcome offers as an Essential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EssentialSuggestion {
    /// The page to pin: the site's front page.
    pub url: String,
    /// Its title, or the host when the front page has none.
    pub title: String,
    /// The host without `www.`, shown under the title.
    pub host: String,
}

/// The human's most visited sites, one per host, best first, as Essentials to
/// suggest. Leaves out local hosts, hosts in `skip` (such as current Essentials),
/// and pages only agents visited.
#[must_use]
pub fn suggest_essentials(
    history: &[HistoryEntry],
    skip: &[String],
    limit: usize,
) -> Vec<EssentialSuggestion> {
    let skip: HashSet<String> = skip.iter().filter_map(|u| site(u)).map(|s| s.1).collect();
    // Per host: its scheme, total human visits, and the front page's title if seen.
    let mut sites: HashMap<String, (&str, u64, Option<&str>)> = HashMap::new();
    for entry in history.iter().filter(|e| e.human_visits > 0) {
        let Some((scheme, host, front)) = site(&entry.url).map(|(s, h)| {
            let front = is_front_page(&entry.url);
            (s, h, front)
        }) else {
            continue;
        };
        if skip.contains(&host) || !host.contains('.') || is_local(&host) {
            continue;
        }
        let site = sites.entry(host).or_insert((scheme, 0, None));
        site.1 += u64::from(entry.human_visits);
        if front && !entry.title.trim().is_empty() {
            site.2 = Some(entry.title.as_str());
        }
    }
    let mut ranked: Vec<_> = sites.into_iter().collect();
    ranked.sort_by(|a, b| b.1.1.cmp(&a.1.1).then_with(|| a.0.cmp(&b.0)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(host, (scheme, _, title))| EssentialSuggestion {
            url: format!("{scheme}://{host}/"),
            title: title.map_or_else(|| host.clone(), str::to_owned),
            host,
        })
        .collect()
}

/// The scheme and the host without `www.`, for `http` and `https` URLs.
fn site(url: &str) -> Option<(&'static str, String)> {
    let (scheme, rest) = match url.strip_prefix("https://") {
        Some(rest) => ("https", rest),
        None => ("http", url.strip_prefix("http://")?),
    };
    let host = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    (!host.is_empty()).then_some((scheme, host))
}

fn is_front_page(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split_once('/').is_none_or(|(_, path)| path.is_empty())
}

fn is_local(host: &str) -> bool {
    let name = host.split(':').next().unwrap_or(host);
    name == "localhost"
        || name.ends_with(".local")
        || name.ends_with(".localhost")
        || name.chars().all(|c| c.is_ascii_digit() || c == '.')
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use tandem_history::Visitor;

    use super::*;

    fn page(url: &str, title: &str, human: u32) -> HistoryEntry {
        HistoryEntry {
            url: url.into(),
            title: title.into(),
            human_visits: human,
            agent_visits: 0,
            last_visit: UNIX_EPOCH,
            last_visitor: Visitor::Human,
        }
    }

    #[test]
    fn steps_walk_in_order() {
        assert_eq!(WelcomeStep::Hello.back(), None);
        assert_eq!(WelcomeStep::Hello.next(), Some(WelcomeStep::Import));
        assert_eq!(WelcomeStep::Search.back(), Some(WelcomeStep::Essentials));
        assert_eq!(WelcomeStep::DefaultBrowser.next(), None);
        assert_eq!(WelcomeStep::Hello.progress(), "");
        assert_eq!(WelcomeStep::Import.progress(), "1 of 4");
        assert_eq!(WelcomeStep::DefaultBrowser.progress(), "4 of 4");
        assert_eq!(WelcomeStep::DefaultBrowser.next_label(), "Start browsing");
    }

    #[test]
    fn copy_is_calm() {
        for step in WelcomeStep::ALL {
            for line in [step.title(), step.subtitle(), step.next_label()] {
                assert!(!line.contains('!'), "{line}");
                assert!(
                    line.chars().next().is_some_and(char::is_uppercase),
                    "{line}"
                );
            }
        }
        assert!(WelcomeStep::Hello.title().contains("tandem"));
    }

    #[test]
    fn sites_rank_by_total_visits_one_per_host() {
        let history = vec![
            page("https://github.com/a/b/pull/1", "PR", 30),
            page("https://www.github.com/", "GitHub", 5),
            page("https://news.ycombinator.com/item?id=1", "Story", 20),
            page("https://docs.rs/serde", "serde", 2),
        ];
        let got = suggest_essentials(&history, &[], 2);
        assert_eq!(
            got,
            vec![
                EssentialSuggestion {
                    url: "https://github.com/".into(),
                    title: "GitHub".into(),
                    host: "github.com".into(),
                },
                EssentialSuggestion {
                    url: "https://news.ycombinator.com/".into(),
                    title: "news.ycombinator.com".into(),
                    host: "news.ycombinator.com".into(),
                },
            ]
        );
    }

    #[test]
    fn skips_local_agent_only_and_existing_sites() {
        let history = vec![
            page("http://localhost:3000/", "Dev", 99),
            page("http://127.0.0.1:8080/", "Dev", 99),
            page("http://printer.local/", "Printer", 99),
            page("https://agent.test/", "Crawled", 0),
            page("https://mail.example.com/inbox", "Inbox", 9),
            page("https://calendar.example.com/", "Calendar", 3),
            page("file:///tmp/a.html", "A", 50),
        ];
        let skip = vec!["https://mail.example.com/".to_owned()];
        let got = suggest_essentials(&history, &skip, MAX_SUGGESTIONS);
        let hosts: Vec<&str> = got.iter().map(|s| s.host.as_str()).collect();
        assert_eq!(hosts, vec!["calendar.example.com"]);
    }

    #[test]
    fn front_pages_are_recognised() {
        assert!(is_front_page("https://a.test/"));
        assert!(is_front_page("https://a.test"));
        assert!(!is_front_page("https://a.test/x"));
        assert!(!is_front_page("https://a.test/?q=1"));
    }
}
