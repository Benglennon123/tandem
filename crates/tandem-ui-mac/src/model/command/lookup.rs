//! History lookups for the command bar, and the rows kept between them.
//!
//! A lookup reads SQLite, so the chrome runs it off the main thread. Until its
//! answer arrives, the bar works from the rows of the last lookup, matched again
//! against the new query. Matching is in memory and quick.

use std::time::SystemTime;

use tandem_history::{HistoryEntry, HistoryStore};

use super::{CommandMode, HISTORY_LIMIT};

/// Which history read a lookup makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupKind {
    /// Pages to fuzzy match, by frecency.
    Candidates,
    /// Pages newest first, for the history view.
    Recent,
}

/// One history read the bar needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryQuery {
    /// Which read.
    pub kind: LookupKind,
    /// The trimmed input it is for.
    pub text: String,
}

/// The rows a [`HistoryQuery`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryAnswer {
    /// The query answered.
    pub query: HistoryQuery,
    /// Pages found, in the order the read returns them.
    pub entries: Vec<HistoryEntry>,
}

impl HistoryQuery {
    /// The read the bar needs for `input` in `mode`.
    #[must_use]
    pub fn for_input(mode: CommandMode, input: &str) -> Self {
        let kind = match mode {
            CommandMode::History | CommandMode::Closed => LookupKind::Recent,
            CommandMode::NewTab | CommandMode::EditUrl(_) => LookupKind::Candidates,
        };
        Self {
            kind,
            text: input.trim().to_owned(),
        }
    }

    /// Reads history. Slow: call off the main thread. A failed read finds nothing.
    #[must_use]
    pub fn run(self, store: &HistoryStore) -> HistoryAnswer {
        let found = match self.kind {
            LookupKind::Candidates => store.candidates(&self.text, SystemTime::now()),
            LookupKind::Recent => store.recent(&self.text, HISTORY_LIMIT),
        };
        let entries = found.unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read history");
            Vec::new()
        });
        HistoryAnswer {
            query: self,
            entries,
        }
    }
}

/// The last answer, and whether it is still current.
#[derive(Debug, Clone, Default)]
pub(super) struct Found {
    answer: Option<HistoryAnswer>,
    fresh: bool,
}

impl Found {
    /// True if the last answer is current and is for `query`.
    pub(super) fn answers(&self, query: &HistoryQuery) -> bool {
        self.fresh && self.answer.as_ref().is_some_and(|a| a.query == *query)
    }

    /// Keeps the rows, but looks history up again on the next query.
    pub(super) fn mark_stale(&mut self) {
        self.fresh = false;
    }

    pub(super) fn store(&mut self, answer: HistoryAnswer) {
        self.answer = Some(answer);
        self.fresh = true;
    }

    /// Drops a page the human removed from history.
    pub(super) fn remove(&mut self, url: &str) {
        if let Some(answer) = &mut self.answer {
            answer.entries.retain(|e| e.url != url);
        }
    }

    /// Pages to match against the input: every kept row. The caller scores them.
    pub(super) fn candidates(&self) -> &[HistoryEntry] {
        self.answer.as_ref().map_or(&[], |a| &a.entries)
    }

    /// Pages for the history view: the kept rows that hold every word of `text`
    /// in their URL or title, newest first.
    pub(super) fn recent(&self, text: &str) -> Vec<&HistoryEntry> {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        let mut out: Vec<&HistoryEntry> = self
            .candidates()
            .iter()
            .filter(|e| {
                let (url, title) = (e.url.to_lowercase(), e.title.to_lowercase());
                words.iter().all(|w| url.contains(w) || title.contains(w))
            })
            .collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
        out.truncate(HISTORY_LIMIT);
        out
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tandem_history::Visitor;

    use super::*;

    fn entry(url: &str, title: &str, age: u64) -> HistoryEntry {
        HistoryEntry {
            url: url.to_owned(),
            title: title.to_owned(),
            human_visits: 1,
            agent_visits: 0,
            last_visit: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 - age),
            last_visitor: Visitor::Human,
        }
    }

    #[test]
    fn kept_rows_answer_only_their_own_query_while_fresh() {
        let q = HistoryQuery::for_input(CommandMode::NewTab, " git ");
        assert_eq!(q.text, "git");
        let mut found = Found::default();
        assert!(!found.answers(&q));
        found.store(HistoryAnswer {
            query: q.clone(),
            entries: Vec::new(),
        });
        assert!(found.answers(&q));
        assert!(!found.answers(&HistoryQuery::for_input(CommandMode::History, "git")));
        found.mark_stale();
        assert!(!found.answers(&q));
    }

    #[test]
    fn recent_filters_kept_rows_by_every_word_newest_first() {
        let mut found = Found::default();
        found.store(HistoryAnswer {
            query: HistoryQuery::for_input(CommandMode::NewTab, ""),
            entries: vec![
                entry("https://a.test/rust", "Old rust notes", 50),
                entry("https://b.test/", "Rust book", 10),
                entry("https://c.test/", "Other", 1),
            ],
        });
        let urls: Vec<_> = found
            .recent("rust")
            .iter()
            .map(|e| e.url.as_str())
            .collect();
        assert_eq!(urls, ["https://b.test/", "https://a.test/rust"]);
        assert_eq!(found.recent("rust notes").len(), 1);
        found.remove("https://b.test/");
        assert_eq!(found.recent("rust").len(), 1);
    }
}
