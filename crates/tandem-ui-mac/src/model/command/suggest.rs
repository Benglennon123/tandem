//! Live search suggestions: the engine's answer, and the rows made from it.

use serde_json::Value;
use tandem_settings::SearchEngine;

use super::bang;
use super::{Browser, CommandAction, CommandBar, CommandItem, InputKind, RowKind, interpret_with};

/// Most suggestions shown at once.
pub(super) const MAX_SUGGESTIONS: usize = 4;

/// Reads an OpenSearch suggestion answer: `[query, [suggestion, ...], ...]`.
/// Anything else gives no suggestions.
#[must_use]
pub fn parse_suggestions(body: &[u8]) -> Vec<String> {
    let Ok(Value::Array(parts)) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    let Some(Value::Array(list)) = parts.get(1) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Suggestions for the input, and whether the bar may ask for them.
#[derive(Debug, Clone)]
pub(super) struct Suggestions {
    enabled: bool,
    private: bool,
    /// The query the list answers.
    query: String,
    list: Vec<String>,
}

impl Default for Suggestions {
    fn default() -> Self {
        Self {
            enabled: true,
            private: false,
            query: String::new(),
            list: Vec::new(),
        }
    }
}

impl Suggestions {
    /// The same settings with no suggestions, for a closed bar.
    pub(super) fn closed(&self) -> Self {
        Self {
            enabled: self.enabled,
            private: self.private,
            ..Self::default()
        }
    }

    pub(super) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.clear();
        }
    }

    pub(super) fn set_private(&mut self, private: bool) {
        self.private = private;
        if private {
            self.clear();
        }
    }

    /// True if suggestions may be fetched and shown.
    pub(super) fn allowed(&self) -> bool {
        self.enabled && !self.private
    }

    pub(super) fn clear(&mut self) {
        self.query.clear();
        self.list.clear();
    }

    pub(super) fn store(&mut self, query: &str, list: Vec<String>) {
        query.clone_into(&mut self.query);
        self.list = list;
    }

    /// The input changed to `query`. Keeps the suggestions that still start with
    /// it, so the list does not blink empty while the new answer is on its way.
    pub(super) fn retain_for(&mut self, query: &str) {
        if query.is_empty() || !self.allowed() {
            self.clear();
            return;
        }
        if query == self.query {
            return;
        }
        let lower = query.to_lowercase();
        self.list.retain(|s| s.to_lowercase().starts_with(&lower));
    }

    pub(super) fn list(&self) -> &[String] {
        &self.list
    }
}

/// Rows for the suggestions that say more than `query` itself.
pub(super) fn suggestion_items(
    query: &str,
    list: &[String],
    search: &SearchEngine,
) -> Vec<CommandItem> {
    let typed = query.trim().to_lowercase();
    let mut seen = vec![typed];
    let mut out = Vec::new();
    for s in list {
        let key = s.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(CommandItem {
            action: CommandAction::Open(search.search_url(s)),
            title: s.clone(),
            subtitle: String::new(),
            hint: "Search",
            agent: false,
            kind: RowKind::Suggestion,
        });
        if out.len() == MAX_SUGGESTIONS {
            break;
        }
    }
    out
}

/// The command bar's side of suggestions: what to fetch, and what came back.
impl CommandBar {
    /// The text to fetch suggestions for now, if any. `None` while suggestions
    /// are off, in a private window, in the history view or for an address.
    #[must_use]
    pub fn suggestion_query(&self) -> Option<String> {
        let mode = self.mode?;
        if !mode.searches_the_web() || self.search.suggest_url("").is_none() {
            return None;
        }
        let q = self.query.trim();
        if q.is_empty()
            || bang::parse(q).is_some()
            || interpret_with(q, &self.search).kind == InputKind::Url
        {
            return None;
        }
        self.suggestions.allowed().then(|| q.to_owned())
    }

    /// The suggestions to fetch now: the query and the engine's suggest URL for
    /// it. Each query is asked for once.
    pub fn take_suggestion_request(&mut self) -> Option<(String, String)> {
        let q = self.suggestion_query()?;
        if q == self.suggest_asked {
            return None;
        }
        let url = self.search.suggest_url(&q)?;
        self.suggest_asked.clone_from(&q);
        Some((q, url))
    }

    /// Suggestions arrived for `query`. Dropped unless it is still the input.
    pub fn suggestions_arrived(&mut self, query: &str, list: Vec<String>, browser: &Browser) {
        if self.mode.is_none() || query != self.query.trim() || !self.suggestions.allowed() {
            tracing::trace!(query, "stale suggestions dropped");
            return;
        }
        self.suggestions.store(query, list);
        self.refresh(browser);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opensearch_answers() {
        let google = br#"["rust",["rust","rust lang","rust book"]]"#;
        assert_eq!(
            parse_suggestions(google),
            ["rust", "rust lang", "rust book"]
        );
        let bing = br#"["ru",["ru paul"," "],[],[]]"#;
        assert_eq!(parse_suggestions(bing), ["ru paul"]);
        assert!(parse_suggestions(b"{}").is_empty());
        assert!(parse_suggestions(b"not json").is_empty());
        assert!(parse_suggestions(br#"["x"]"#).is_empty());
    }

    #[test]
    fn rows_skip_the_query_and_repeats() {
        let list = ["Rust".to_owned(), "rust lang".into(), "Rust Lang".into()];
        let rows = suggestion_items("rust", &list, &SearchEngine::DuckDuckGo);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "rust lang");
        assert_eq!(
            rows[0].action,
            CommandAction::Open("https://duckduckgo.com/?q=rust+lang".into())
        );
    }

    #[test]
    fn typing_on_keeps_matching_suggestions() {
        let mut s = Suggestions::default();
        s.store("ru", vec!["rust".into(), "ruby".into()]);
        s.retain_for("rus");
        assert_eq!(s.list(), ["rust"]);
        s.retain_for("");
        assert!(s.list().is_empty());
    }

    #[test]
    fn private_or_off_means_none() {
        let mut s = Suggestions::default();
        assert!(s.allowed());
        s.store("a", vec!["ab".into()]);
        s.set_private(true);
        assert!(!s.allowed());
        assert!(s.list().is_empty());
        let mut off = Suggestions::default();
        off.set_enabled(false);
        assert!(!off.closed().allowed());
    }
}
