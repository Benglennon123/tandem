//! The floating command bar: what is typed, what it matches, and what Return does.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::SystemTime;

use tandem_core::TabId;
use tandem_history::HistoryStore;

use super::browser::Browser;
use super::fuzzy::fuzzy_match;
use super::history_rows::{history_item, history_items, match_history, prefill_items};
use super::input::{InputKind, interpret_with};
use tandem_settings::SearchEngine;

/// Most results shown at once.
pub const MAX_ITEMS: usize = 8;

/// Most pages the history view lists. The list scrolls with the selection.
pub const HISTORY_LIMIT: usize = 200;

/// Rows kept for history pages when the bar opens empty, so many open tabs do
/// not crowd them out.
const PREFILL_HISTORY_SLOTS: usize = 3;

/// Why the command bar is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandMode {
    /// Cmd+T. Return opens a new tab or switches to a matching one.
    NewTab,
    /// Cmd+L. Return loads the input in this tab.
    EditUrl(TabId),
    /// Cmd+Y. Lists history, newest first. Return opens a page in a new tab.
    History,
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
    /// Index of the first shown result, when there are more than [`MAX_ITEMS`].
    scroll: usize,
    history: Option<Arc<HistoryStore>>,
}

impl CommandBar {
    /// Opens the bar. Cmd+L starts with the tab's URL as the query.
    pub fn open(&mut self, mode: CommandMode, browser: &Browser) {
        self.mode = Some(mode);
        let query = match mode {
            CommandMode::NewTab | CommandMode::History => String::new(),
            CommandMode::EditUrl(tab) => {
                browser.tab(tab).map(|t| t.url.clone()).unwrap_or_default()
            }
        };
        self.set_query(query, browser);
    }

    /// Closes the bar and clears it. The search engine and history store stay.
    pub fn close(&mut self) {
        let search = std::mem::take(&mut self.search);
        let history = self.history.take();
        *self = Self {
            search,
            history,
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

    /// Feeds browsing history into the results. `None` leaves only typed URLs.
    pub fn set_history(&mut self, history: Option<Arc<HistoryStore>>) {
        self.history = history;
    }

    /// Grey text in the empty input.
    #[must_use]
    pub fn placeholder(&self) -> &'static str {
        match self.mode {
            Some(CommandMode::History) => "Search history",
            _ => "Search or enter address",
        }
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

    /// Results shown now, best first. At most [`MAX_ITEMS`].
    #[must_use]
    pub fn items(&self) -> &[CommandItem] {
        let end = (self.scroll + MAX_ITEMS).min(self.items.len());
        &self.items[self.scroll.min(end)..end]
    }

    /// Every result, including those scrolled out of view.
    #[must_use]
    pub fn all_items(&self) -> &[CommandItem] {
        &self.items
    }

    /// Index of the highlighted result within [`CommandBar::items`].
    #[must_use]
    pub fn selected(&self) -> usize {
        self.selected - self.scroll
    }

    /// Replaces the input and recomputes results. Selection returns to the top.
    pub fn set_query(&mut self, query: impl Into<String>, browser: &Browser) {
        self.query = query.into();
        self.items = match self.mode {
            Some(mode) => results(
                mode,
                &self.query,
                browser,
                &self.search,
                self.history.as_deref(),
            ),
            None => Vec::new(),
        };
        self.selected = 0;
        self.scroll = 0;
    }

    /// Moves the highlight up or down, stopping at the ends.
    pub fn move_selection(&mut self, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        let last = self.items.len() - 1;
        self.selected = self.selected.saturating_add_signed(delta).min(last);
        self.scroll_to_selection();
    }

    /// Highlights a shown result directly, as the pointer does. `index` counts
    /// within [`CommandBar::items`].
    pub fn select(&mut self, index: usize) {
        if index < self.items().len() {
            self.selected = self.scroll + index;
        }
    }

    fn scroll_to_selection(&mut self) {
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + MAX_ITEMS {
            self.scroll = self.selected + 1 - MAX_ITEMS;
        }
    }

    /// In the history view, removes the highlighted page from history and from
    /// the list. Returns true if it removed one.
    pub fn remove_selected(&mut self, browser: &Browser) -> bool {
        let (Some(CommandMode::History), Some(history)) = (self.mode, &self.history) else {
            return false;
        };
        let Some(CommandAction::Open(url)) = self.items.get(self.selected).map(|i| &i.action)
        else {
            return false;
        };
        if let Err(error) = history.remove(url) {
            tracing::warn!(%error, "could not remove a history entry");
            return false;
        }
        let (selected, scroll) = (self.selected, self.scroll);
        let query = std::mem::take(&mut self.query);
        self.set_query(query, browser);
        if !self.items.is_empty() {
            self.selected = selected.min(self.items.len() - 1);
            self.scroll = scroll.min(self.selected);
            self.scroll_to_selection();
        }
        true
    }

    /// Chooses the highlighted result and closes the bar.
    pub fn choose(&mut self) -> Option<CommandOutcome> {
        let mode = self.mode?;
        let item = self.items.get(self.selected)?.clone();
        self.close();
        Some(match (item.action, mode) {
            (CommandAction::SwitchTab(tab), _) => CommandOutcome::SwitchTab(tab),
            (CommandAction::Open(url), CommandMode::NewTab | CommandMode::History) => {
                CommandOutcome::OpenNewTab(url)
            }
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
    history: Option<&HistoryStore>,
) -> Vec<CommandItem> {
    let q = query.trim();
    let current = match mode {
        CommandMode::EditUrl(tab) => Some(tab),
        CommandMode::NewTab => None,
        CommandMode::History => return history_items(q, history),
    };

    if q.is_empty() {
        return prefill(browser, current, history);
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
    let mut seen: HashSet<String> = open_urls.iter().map(|u| (*u).to_owned()).collect();
    seen.insert(typed.url.clone());
    if let Some(history) = history {
        let now = SystemTime::now();
        let candidates = history.candidates(q, now).unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read history");
            Vec::new()
        });
        for entry in candidates {
            if seen.contains(&entry.url) {
                continue;
            }
            if let Some((score, strong)) = match_history(q, &entry, now) {
                seen.insert(entry.url.clone());
                scored.push((score, strong, history_item(&entry)));
            }
        }
    }
    for url in browser.typed_urls() {
        if seen.contains(url) {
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

/// Nothing typed yet: the tabs of this space, then pages from history that are
/// not open anywhere.
fn prefill(
    browser: &Browser,
    current: Option<TabId>,
    history: Option<&HistoryStore>,
) -> Vec<CommandItem> {
    let tabs: Vec<CommandItem> = browser
        .active_space()
        .ordered()
        .filter(|id| Some(*id) != current)
        .filter_map(|id| browser.tab(id))
        .map(|t| switch_item(t.id, t.display_title(), t.url.clone()))
        .collect();
    let open: HashSet<&str> = browser
        .spaces()
        .iter()
        .flat_map(|space| space.ordered())
        .filter_map(|id| browser.tab(id))
        .map(|t| t.url.as_str())
        .collect();
    let pages = prefill_items(history, &open, MAX_ITEMS);
    let tab_rows = MAX_ITEMS - pages.len().min(PREFILL_HISTORY_SLOTS);
    let mut out: Vec<CommandItem> = tabs.into_iter().take(tab_rows).collect();
    let room = MAX_ITEMS - out.len();
    out.extend(pages.into_iter().take(room));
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
    use tandem_history::Visitor;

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

    fn with_history(visits: &[(&str, &str, u32, Visitor)]) -> anyhow::Result<Arc<HistoryStore>> {
        let history = HistoryStore::in_memory()?;
        for (url, title, count, who) in visits {
            for _ in 0..*count {
                history.record_visit(url, title, who, SystemTime::now())?;
            }
        }
        Ok(Arc::new(history))
    }

    fn opens(bar: &CommandBar) -> Vec<String> {
        bar.all_items()
            .iter()
            .filter_map(|i| match &i.action {
                CommandAction::Open(url) if i.hint != "Search" => Some(url.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn history_is_suggested_by_title_and_ranked_by_frecency() -> anyhow::Result<()> {
        let (b, _, _) = sample();
        let history = with_history(&[
            ("https://rare.test/rust", "Rust notes", 1, Visitor::Human),
            ("https://often.test/rust", "Rust notes", 9, Visitor::Human),
            ("https://other.test/", "Unrelated", 9, Visitor::Human),
        ])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("rust notes", &b);
        assert_eq!(
            opens(&bar),
            ["https://often.test/rust", "https://rare.test/rust"]
        );
        let item = bar.all_items().iter().find(|i| i.title == "Rust notes");
        assert_eq!(item.map(|i| i.subtitle.as_str()), Some("often.test/rust"));
        Ok(())
    }

    #[test]
    fn history_skips_open_tabs_and_typed_duplicates() -> anyhow::Result<()> {
        let (mut b, gh, _) = sample();
        b.record_typed("https://news.ycombinator.com/");
        let history = with_history(&[
            ("https://github.com/", "GitHub", 3, Visitor::Human),
            (
                "https://news.ycombinator.com/",
                "Hacker News",
                3,
                Visitor::Human,
            ),
        ])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("h", &b);
        let switch = bar
            .all_items()
            .iter()
            .filter(|i| i.action == CommandAction::SwitchTab(gh))
            .count();
        assert_eq!(switch, 1);
        assert_eq!(opens(&bar), ["https://news.ycombinator.com/"]);
        assert!(bar.all_items().iter().any(|i| i.title == "Hacker News"));
        Ok(())
    }

    #[test]
    fn a_visited_host_prefix_leads_over_search() -> anyhow::Result<()> {
        let b = Browser::default();
        let history = with_history(&[
            ("https://crates.io/", "crates.io", 2, Visitor::Human),
            (
                "https://crawl.test/",
                "",
                5,
                Visitor::Agent("Claude".into()),
            ),
        ])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("crat", &b);
        assert_eq!(
            bar.items()[0].action,
            CommandAction::Open("https://crates.io/".into())
        );
        // A host only an agent visited does not take the lead.
        bar.set_query("crawl", &b);
        assert_eq!(bar.items()[0].hint, "Search");
        Ok(())
    }

    #[test]
    fn history_view_lists_newest_first_and_searches() -> anyhow::Result<()> {
        let b = Browser::default();
        let history = with_history(&[
            ("https://a.test/", "Alpha", 1, Visitor::Human),
            (
                "https://b.test/",
                "Beta",
                1,
                Visitor::Agent("Claude".into()),
            ),
        ])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::History, &b);
        assert_eq!(bar.placeholder(), "Search history");
        let titles: Vec<_> = bar.items().iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Beta", "Alpha"]);
        assert_eq!(bar.items()[0].subtitle, "b.test · Claude, just now");
        assert_eq!(bar.items()[1].subtitle, "a.test · you, just now");
        bar.set_query("alp", &b);
        assert_eq!(bar.items().len(), 1);
        assert_eq!(
            bar.choose(),
            Some(CommandOutcome::OpenNewTab("https://a.test/".into()))
        );
        Ok(())
    }

    #[test]
    fn history_view_removes_the_selected_page() -> anyhow::Result<()> {
        let b = Browser::default();
        let history = with_history(&[
            ("https://a.test/", "A", 1, Visitor::Human),
            ("https://b.test/", "B", 1, Visitor::Human),
            ("https://c.test/", "C", 1, Visitor::Human),
        ])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(Arc::clone(&history)));
        bar.open(CommandMode::History, &b);
        bar.move_selection(1);
        let gone = bar.items()[1].action.clone();
        assert!(bar.remove_selected(&b));
        assert_eq!(bar.items().len(), 2);
        assert!(bar.items().iter().all(|i| i.action != gone));
        assert_eq!(bar.selected(), 1);
        assert_eq!(history.recent("", 10)?.len(), 2);
        // Outside the history view nothing is removed.
        bar.open(CommandMode::NewTab, &b);
        assert!(!bar.remove_selected(&b));
        Ok(())
    }

    #[test]
    fn history_view_scrolls_with_the_selection() -> anyhow::Result<()> {
        let b = Browser::default();
        let history = HistoryStore::in_memory()?;
        for i in 0..20 {
            history.record_visit(
                &format!("https://p{i}.test/"),
                "",
                &Visitor::Human,
                SystemTime::now(),
            )?;
        }
        let mut bar = CommandBar::default();
        bar.set_history(Some(Arc::new(history)));
        bar.open(CommandMode::History, &b);
        assert_eq!(bar.all_items().len(), 20);
        assert_eq!(bar.items().len(), MAX_ITEMS);
        bar.move_selection(10);
        assert_eq!(bar.selected(), MAX_ITEMS - 1);
        assert_eq!(bar.items()[MAX_ITEMS - 1], bar.all_items()[10]);
        bar.move_selection(-10);
        assert_eq!(bar.selected(), 0);
        assert_eq!(bar.items()[0], bar.all_items()[0]);
        Ok(())
    }

    #[test]
    fn closing_keeps_the_history_store() -> anyhow::Result<()> {
        let b = Browser::default();
        let history = with_history(&[("https://a.test/", "A", 1, Visitor::Human)])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::History, &b);
        bar.close();
        bar.open(CommandMode::History, &b);
        assert_eq!(bar.items().len(), 1);
        Ok(())
    }

    #[test]
    fn empty_bar_prefills_tabs_then_history() -> anyhow::Result<()> {
        let (b, gh, docs) = sample();
        let history = with_history(&[
            ("https://rare.test/", "Rare", 1, Visitor::Human),
            ("https://often.test/", "Often", 9, Visitor::Human),
            // Open already, so it shows as a tab, not again as a page.
            ("https://github.com/", "GitHub", 5, Visitor::Human),
            // Only an agent went here. Not the human's page to suggest.
            (
                "https://crawled.test/",
                "Crawled",
                9,
                Visitor::Agent("Claude".into()),
            ),
        ])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        let actions: Vec<_> = bar.items().iter().map(|i| i.action.clone()).collect();
        assert_eq!(
            actions,
            vec![
                CommandAction::SwitchTab(gh),
                CommandAction::SwitchTab(docs),
                CommandAction::Open("https://often.test/".into()),
                CommandAction::Open("https://rare.test/".into()),
            ]
        );
        assert_eq!(
            bar.choose(),
            Some(CommandOutcome::SwitchTab(gh)),
            "the first tab stays highlighted"
        );
        Ok(())
    }

    #[test]
    fn many_tabs_leave_room_for_history_prefills() -> anyhow::Result<()> {
        let mut b = Browser::default();
        for n in 0..12 {
            b.open_tab(format!("https://tab{n}.test/"), "");
        }
        let history = with_history(&[
            ("https://a.test/", "A", 3, Visitor::Human),
            ("https://b.test/", "B", 2, Visitor::Human),
            ("https://c.test/", "C", 1, Visitor::Human),
            ("https://d.test/", "D", 1, Visitor::Human),
        ])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        assert_eq!(bar.all_items().len(), MAX_ITEMS);
        assert_eq!(opens(&bar).len(), PREFILL_HISTORY_SLOTS);
        Ok(())
    }

    #[test]
    fn empty_bar_without_tabs_shows_history_alone() -> anyhow::Result<()> {
        let b = Browser::default();
        let history = with_history(&[("https://a.test/", "A", 1, Visitor::Human)])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        assert_eq!(opens(&bar), vec!["https://a.test/".to_owned()]);
        Ok(())
    }

    #[test]
    fn closed_bar_chooses_nothing() {
        let mut bar = CommandBar::default();
        assert_eq!(bar.choose(), None);
    }
}
