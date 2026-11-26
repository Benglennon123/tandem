//! The floating command bar: what is typed, what it matches, and what Return does.

use tandem_core::TabId;

use super::browser::Browser;
use super::fuzzy::fuzzy_match;
use super::input::{InputKind, interpret_with};
use tandem_settings::SearchEngine;

/// Most results shown at once.
pub const MAX_ITEMS: usize = 8;

/// Why the command bar is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandMode {
    /// Cmd+T. Return opens a new tab or switches to a matching one.
    NewTab,
    /// Cmd+L. Return loads the input in this tab.
    EditUrl(TabId),
}

/// What a result does when chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandAction {
    /// Show an open tab.
    SwitchTab(TabId),
    /// Load a URL.
    Open(String),
}

/// One row in the results list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandItem {
    /// What choosing it does.
    pub action: CommandAction,
    /// Main line.
    pub title: String,
    /// Second line, usually a URL.
    pub subtitle: String,
    /// Short label on the right, such as "Switch to tab".
    pub hint: &'static str,
}

/// The result of choosing an item. The caller applies it to the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandOutcome {
    /// Show this tab.
    SwitchTab(TabId),
    /// Open this URL in a new tab.
    OpenNewTab(String),
    /// Load this URL in an existing tab.
    Navigate {
        /// Tab to load it in.
        tab: TabId,
        /// URL to load.
        url: String,
    },
}

/// Command bar state.
#[derive(Debug, Clone, Default)]
pub struct CommandBar {
    mode: Option<CommandMode>,
    query: String,
    items: Vec<CommandItem>,
    selected: usize,
    search: SearchEngine,
}

impl CommandBar {
    /// Opens the bar. Cmd+L starts with the tab's URL as the query.
    pub fn open(&mut self, mode: CommandMode, browser: &Browser) {
        self.mode = Some(mode);
        let query = match mode {
            CommandMode::NewTab => String::new(),
            CommandMode::EditUrl(tab) => {
                browser.tab(tab).map(|t| t.url.clone()).unwrap_or_default()
            }
        };
        self.set_query(query, browser);
    }

    /// Closes the bar and clears it. The search engine stays.
    pub fn close(&mut self) {
        let search = std::mem::take(&mut self.search);
        *self = Self {
            search,
            ..Self::default()
        };
    }

    /// Sets where typed text that is not a URL is searched.
    pub fn set_search_engine(&mut self, engine: SearchEngine) {
        self.search = engine;
    }

    /// Where typed text that is not a URL is searched.
    #[must_use]
    pub fn search_engine(&self) -> &SearchEngine {
        &self.search
    }

    /// True while the bar is showing.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.mode.is_some()
    }

    /// Why the bar is open, if it is.
    #[must_use]
    pub fn mode(&self) -> Option<CommandMode> {
        self.mode
    }

    /// Current input text.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Current results, best first.
    #[must_use]
    pub fn items(&self) -> &[CommandItem] {
        &self.items
    }

    /// Index of the highlighted result.
    #[must_use]
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Replaces the input and recomputes results. Selection returns to the top.
    pub fn set_query(&mut self, query: impl Into<String>, browser: &Browser) {
        self.query = query.into();
        self.items = match self.mode {
            Some(mode) => results(mode, &self.query, browser, &self.search),
            None => Vec::new(),
        };
        self.selected = 0;
    }

    /// Moves the highlight up or down, stopping at the ends.
    pub fn move_selection(&mut self, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        let last = self.items.len() - 1;
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }

    /// Highlights a result directly, as the pointer does.
    pub fn select(&mut self, index: usize) {
        if index < self.items.len() {
            self.selected = index;
        }
    }

    /// Chooses the highlighted result and closes the bar.
    pub fn choose(&mut self) -> Option<CommandOutcome> {
        let mode = self.mode?;
        let item = self.items.get(self.selected)?.clone();
        self.close();
        Some(match (item.action, mode) {
            (CommandAction::SwitchTab(tab), _) => CommandOutcome::SwitchTab(tab),
            (CommandAction::Open(url), CommandMode::NewTab) => CommandOutcome::OpenNewTab(url),
            (CommandAction::Open(url), CommandMode::EditUrl(tab)) => {
                CommandOutcome::Navigate { tab, url }
            }
        })
    }
}

fn results(
    mode: CommandMode,
    query: &str,
    browser: &Browser,
    search: &SearchEngine,
) -> Vec<CommandItem> {
    let q = query.trim();
    let current = match mode {
        CommandMode::EditUrl(tab) => Some(tab),
        CommandMode::NewTab => None,
    };

    if q.is_empty() {
        // Nothing typed yet: offer the tabs of this space.
        let space = browser.active_space();
        return space
            .ordered()
            .filter(|id| Some(*id) != current)
            .filter_map(|id| browser.tab(id))
            .take(MAX_ITEMS)
            .map(|t| switch_item(t.id, t.display_title(), t.url.clone()))
            .collect();
    }

    let typed = interpret_with(q, search);
    let typed_item = match typed.kind {
        InputKind::Url => CommandItem {
            action: CommandAction::Open(typed.url.clone()),
            title: q.to_owned(),
            // No need to repeat the URL when it is exactly what was typed.
            subtitle: if typed.url == q {
                String::new()
            } else {
                typed.url.clone()
            },
            hint: "Open",
        },
        InputKind::Search => CommandItem {
            action: CommandAction::Open(typed.url.clone()),
            title: q.to_owned(),
            subtitle: match search {
                SearchEngine::Custom { .. } => "Search the web".to_owned(),
                engine => format!("Search with {}", engine.name()),
            },
            hint: "Search",
        },
    };

    // Score open tabs on title and URL, and typed URLs not already open.
    let mut scored: Vec<(i64, bool, CommandItem)> = Vec::new();
    let mut open_urls = Vec::new();
    for space in browser.spaces() {
        for id in space.ordered() {
            let Some(tab) = browser.tab(id) else { continue };
            open_urls.push(tab.url.as_str());
            if Some(id) == current {
                continue;
            }
            let title = tab.display_title();
            let by_title = fuzzy_match(q, &title);
            let by_url = fuzzy_match(q, &tab.host());
            let best = match (by_title, by_url) {
                (Some(a), Some(b)) => Some(if a.score >= b.score { a } else { b }),
                (a, b) => a.or(b),
            };
            if let Some(m) = best {
                let strong = m.is_contiguous() && q.chars().count() >= 2;
                scored.push((m.score, strong, switch_item(id, title, tab.url.clone())));
            }
        }
    }
    for url in browser.typed_urls() {
        if open_urls.contains(&url.as_str()) || *url == typed.url {
            continue;
        }
        if let Some(m) = fuzzy_match(q, url) {
            let item = CommandItem {
                action: CommandAction::Open(url.clone()),
                title: url.clone(),
                subtitle: String::new(),
                hint: "Open",
            };
            scored.push((m.score - 4, false, item));
        }
    }
    scored.sort_by_key(|s| std::cmp::Reverse(s.0));

    // The typed input leads unless it is plain text and a tab matches it tightly.
    let lead_with_match = typed.kind == InputKind::Search && scored.first().is_some_and(|s| s.1);
    let mut out = Vec::with_capacity(MAX_ITEMS);
    if !lead_with_match {
        out.push(typed_item.clone());
    }
    out.extend(scored.into_iter().map(|s| s.2).take(MAX_ITEMS - 1));
    if lead_with_match {
        out.push(typed_item);
    }
    out.truncate(MAX_ITEMS);
    out
}

fn switch_item(id: TabId, title: String, url: String) -> CommandItem {
    CommandItem {
        action: CommandAction::SwitchTab(id),
        title,
        subtitle: url,
        hint: "Switch to tab",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Browser, TabId, TabId) {
        let mut b = Browser::default();
        let gh = b.open_tab("https://github.com/", "GitHub");
        let docs = b.open_tab("https://docs.rs/", "Docs.rs");
        (b, gh, docs)
    }

    #[test]
    fn empty_query_lists_space_tabs() {
        let (b, gh, docs) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        let actions: Vec<_> = bar.items().iter().map(|i| i.action.clone()).collect();
        assert_eq!(
            actions,
            vec![CommandAction::SwitchTab(gh), CommandAction::SwitchTab(docs)]
        );
    }

    #[test]
    fn tight_tab_match_leads_over_search() {
        let (b, gh, _) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("git", &b);
        assert_eq!(bar.items()[0].action, CommandAction::SwitchTab(gh));
        assert_eq!(bar.items().last().map(|i| i.hint), Some("Search"));
        assert_eq!(bar.choose(), Some(CommandOutcome::SwitchTab(gh)));
        assert!(!bar.is_open());
    }

    #[test]
    fn url_input_leads_and_opens_a_new_tab() {
        let (b, _, _) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("example.com", &b);
        assert_eq!(bar.items()[0].hint, "Open");
        assert_eq!(
            bar.choose(),
            Some(CommandOutcome::OpenNewTab("https://example.com/".into()))
        );
    }

    #[test]
    fn loose_match_does_not_beat_search() {
        let (b, _, _) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("gb", &b);
        assert_eq!(bar.items()[0].hint, "Search");
    }

    #[test]
    fn search_uses_the_chosen_engine_and_survives_close() {
        let (b, _, _) = sample();
        let mut bar = CommandBar::default();
        bar.set_search_engine(SearchEngine::DuckDuckGo);
        bar.open(CommandMode::NewTab, &b);
        bar.close();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("calm browser", &b);
        let search = bar.items().iter().find(|i| i.hint == "Search");
        assert_eq!(
            search.map(|i| i.subtitle.as_str()),
            Some("Search with DuckDuckGo")
        );
        assert_eq!(
            bar.choose(),
            Some(CommandOutcome::OpenNewTab(
                "https://duckduckgo.com/?q=calm+browser".to_owned()
            ))
        );
    }

    #[test]
    fn edit_url_prefills_and_navigates_the_same_tab() {
        let (b, gh, _) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::EditUrl(gh), &b);
        assert_eq!(bar.query(), "https://github.com/");
        bar.set_query("rust-lang.org", &b);
        assert_eq!(
            bar.choose(),
            Some(CommandOutcome::Navigate {
                tab: gh,
                url: "https://rust-lang.org/".into()
            })
        );
    }

    #[test]
    fn edit_url_does_not_offer_the_current_tab() {
        let (b, gh, _) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::EditUrl(gh), &b);
        bar.set_query("github", &b);
        assert!(
            bar.items()
                .iter()
                .all(|i| i.action != CommandAction::SwitchTab(gh))
        );
    }

    #[test]
    fn typed_history_is_suggested() {
        let (mut b, gh, _) = sample();
        b.navigate(gh, "https://news.ycombinator.com/").unwrap();
        b.navigate(gh, "https://github.com/").unwrap();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("ycomb", &b);
        assert!(
            bar.items()
                .iter()
                .any(|i| i.action == CommandAction::Open("https://news.ycombinator.com/".into()))
        );
    }

    #[test]
    fn selection_clamps_and_resets_on_typing() {
        let (b, _, _) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.move_selection(5);
        assert_eq!(bar.selected(), 1);
        bar.move_selection(-9);
        assert_eq!(bar.selected(), 0);
        bar.move_selection(1);
        bar.set_query("d", &b);
        assert_eq!(bar.selected(), 0);
    }

    #[test]
    fn results_are_capped() {
        let mut b = Browser::default();
        for i in 0..20 {
            b.open_tab(format!("https://tab{i}.test/"), format!("Tab {i}"));
        }
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        assert_eq!(bar.items().len(), MAX_ITEMS);
        bar.set_query("tab", &b);
        assert_eq!(bar.items().len(), MAX_ITEMS);
    }

    #[test]
    fn closed_bar_chooses_nothing() {
        let mut bar = CommandBar::default();
        assert_eq!(bar.choose(), None);
    }
}
