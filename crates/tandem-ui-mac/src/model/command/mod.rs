//! The floating command bar: what is typed, what it matches, and what Return does.
//!
//! The bar is plain data. Slow inputs reach it from outside: history rows from a
//! lookup the chrome runs off the main thread, and live search suggestions from
//! the search engine. Each answer names the query it was for, and an answer for an
//! old query is dropped, so typing never waits and never sees stale rows.

mod actions;
mod autofill;
pub mod bang;
mod lookup;
mod results;
mod rows;
mod suggest;

use std::sync::Arc;
use std::time::SystemTime;

use tandem_core::TabId;
use tandem_history::HistoryStore;

use super::browser::Browser;
use super::input::{InputKind, interpret_with};
use super::keys::Command;
use tandem_settings::SearchEngine;

pub use self::actions::{shortcut_label, tool_tip};
pub use self::autofill::host_completion;
pub use self::lookup::{HistoryAnswer, HistoryQuery, LookupKind};
pub use self::rows::{
    KEY_HINT_OPENS, ListLayout, RowKind, alternate, detail, has_lead, headers, key_hints,
    lead_detail, marks, shows_key_hints,
};
pub use self::suggest::parse_suggestions;

/// Most results shown at once.
pub const MAX_ITEMS: usize = 8;

/// Most pages the history view lists. The list scrolls with the selection.
pub const HISTORY_LIMIT: usize = 200;

/// Why the command bar is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandMode {
    /// Cmd+T. Return opens a new tab or switches to a matching one.
    NewTab,
    /// Cmd+L. Return loads the input in this tab.
    EditUrl(TabId),
    /// Cmd+Y. Lists history, newest first. Return opens a page in a new tab.
    History,
    /// Shift+Cmd+Y. Lists recently closed tabs, this space first. Return reopens
    /// one where it was.
    Closed,
}

impl CommandMode {
    /// True for the modes where typed text may become a web search, so bangs
    /// and suggestions apply. The history and closed tab lists only filter.
    #[must_use]
    pub fn searches_the_web(self) -> bool {
        matches!(self, Self::NewTab | Self::EditUrl(_))
    }
}

/// What a result does when chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandAction {
    /// Show an open tab.
    SwitchTab(TabId),
    /// Load a URL.
    Open(String),
    /// Run a chrome command, as its menu item would.
    Run(Command),
    /// Reopen a closed tab where it was.
    Reopen(TabId),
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
    /// The row tells of an agent's doing, such as a tab an agent closed. Its
    /// second line is the agent's voice: mono, in the accent.
    pub agent: bool,
    /// What the row is: picks its icon, its group and its second text.
    pub kind: RowKind,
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
    /// Run this chrome command.
    Run(Command),
    /// Reopen this closed tab where it was.
    Reopen(TabId),
    /// Open this URL in a new tab behind the one showing.
    OpenBackground(String),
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
    /// History rows last looked up. Kept across closes, so the bar opens full.
    found: lookup::Found,
    /// Set when the chrome looks history up off the main thread.
    deferred: bool,
    /// A lookup the chrome has yet to run.
    pending: Option<HistoryQuery>,
    suggestions: suggest::Suggestions,
    /// True once the human moved the highlight. New rows then keep it on its row.
    picked: bool,
    /// The last edit added text, so the input may be completed inline.
    may_autofill: bool,
    /// Set by a delete key. The next edit is then not completed inline.
    deleting: bool,
    /// The rest of the host after the typed text, shown selected in the input.
    autofill: Option<String>,
    /// The last input suggestions were asked for.
    suggest_asked: String,
    /// Whether the active tab's site blocks ads, for the blocking actions.
    site_blocking: Option<bool>,
    /// Offers the web panel commands. Off unless `TANDEM_WEB_PANELS` is on.
    web_panels: bool,
}

impl CommandBar {
    /// Opens the bar. Cmd+L starts with the tab's URL as the query.
    pub fn open(&mut self, mode: CommandMode, browser: &Browser) {
        self.mode = Some(mode);
        self.picked = false;
        self.query.clear();
        // History may have changed since the bar last showed. Look it up again,
        // and show the rows from last time until the new ones arrive.
        self.found.mark_stale();
        let query = match mode {
            CommandMode::NewTab | CommandMode::History | CommandMode::Closed => String::new(),
            CommandMode::EditUrl(tab) => {
                browser.tab(tab).map(|t| t.url.clone()).unwrap_or_default()
            }
        };
        self.set_query(query, browser);
    }

    /// Closes the bar and clears it. Settings, the history store and the last
    /// history rows stay.
    pub fn close(&mut self) {
        let keep = Self {
            search: std::mem::take(&mut self.search),
            history: self.history.take(),
            found: std::mem::take(&mut self.found),
            deferred: self.deferred,
            web_panels: self.web_panels,
            suggestions: self.suggestions.closed(),
            ..Self::default()
        };
        *self = keep;
    }

    /// Sets where typed text that is not a URL is searched.
    pub fn set_search_engine(&mut self, engine: SearchEngine) {
        if engine != self.search {
            self.suggestions.clear();
            self.suggest_asked.clear();
        }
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

    /// With `true`, the bar never reads history itself. It asks through
    /// [`CommandBar::take_history_query`] and waits for
    /// [`CommandBar::history_arrived`], so the chrome can look it up off the main
    /// thread.
    pub fn set_deferred_history(&mut self, deferred: bool) {
        self.deferred = deferred;
    }

    /// Forgets the history rows held for the next open, as after clearing history.
    pub fn forget_history(&mut self) {
        self.found = lookup::Found::default();
    }

    /// Turns live search suggestions on or off.
    pub fn set_suggestions_enabled(&mut self, enabled: bool) {
        self.suggestions.set_enabled(enabled);
    }

    /// Says whether the active tab's site blocks ads and trackers, so the bar offers
    /// to turn it off or on. `None` offers neither. Set before [`CommandBar::open`].
    pub fn set_site_blocking(&mut self, blocking: Option<bool>) {
        self.site_blocking = blocking;
    }

    /// Offers the web panel commands or leaves them out, as the flag has panels.
    pub fn set_web_panels(&mut self, enabled: bool) {
        self.web_panels = enabled;
    }

    /// Marks the bar as part of a private window: no suggestions leave it.
    pub fn set_private(&mut self, private: bool) {
        self.suggestions.set_private(private);
    }

    /// Grey text in the empty input.
    #[must_use]
    pub fn placeholder(&self) -> &'static str {
        match self.mode {
            Some(CommandMode::History) => "Search history",
            Some(CommandMode::Closed) if self.items.is_empty() && self.query.is_empty() => {
                "Nothing closed yet"
            }
            Some(CommandMode::Closed) => "Search closed tabs",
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

    /// Current input text, as typed. An inline completion is not part of it.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The inline completion: the rest of a host that starts with what was typed.
    /// The input shows it after the query, selected, so typing replaces it.
    #[must_use]
    pub fn autofill(&self) -> Option<&str> {
        self.autofill.as_deref()
    }

    /// Results shown now, best first. At most [`MAX_ITEMS`].
    #[must_use]
    pub fn items(&self) -> &[CommandItem] {
        let end = (self.scroll + MAX_ITEMS).min(self.items.len());
        &self.items[self.scroll.min(end)..end]
    }

    /// Every result, including those scrolled out of view.
    #[cfg(test)]
    #[must_use]
    pub fn all_items(&self) -> &[CommandItem] {
        &self.items
    }

    /// Index of the highlighted result within [`CommandBar::items`].
    #[must_use]
    pub fn selected(&self) -> usize {
        self.selected - self.scroll
    }

    /// What the highlighted row offers to warm or load ahead. `private` for a
    /// private window, `agent_tab` when Command L edits an agent's tab. See
    /// [`super::ahead`].
    #[must_use]
    pub fn ahead_target(
        &self,
        private: bool,
        agent_tab: bool,
        now: SystemTime,
    ) -> Option<super::ahead::Target> {
        let item = self.items.get(self.selected)?;
        let CommandAction::Open(url) = &item.action else {
            return None;
        };
        super::ahead::target(&super::ahead::Inputs {
            mode: self.mode?,
            typed: self.query.trim(),
            url: Some(url),
            suggested_search: self.suggested_search(item, url),
            history: self.found.candidates(),
            private,
            agent_tab,
            now,
        })
    }

    /// True when `item` searches the default engine for a query the engine
    /// suggested, as a suggestion row or the typed search matching one exactly.
    /// A bang search opens another site, so it never counts.
    fn suggested_search(&self, item: &CommandItem, url: &str) -> bool {
        matches!(item.kind, RowKind::Search | RowKind::Suggestion)
            && url == self.search.search_url(&item.title)
            && self
                .suggestions
                .list()
                .iter()
                .any(|s| s.eq_ignore_ascii_case(&item.title))
    }

    /// A delete key is about to change the input. The edit that follows removes
    /// text, so it is never completed inline.
    pub fn note_deletion(&mut self) {
        self.deleting = true;
    }

    /// Replaces the input and recomputes results. Selection returns to the top.
    pub fn set_query(&mut self, query: impl Into<String>, browser: &Browser) {
        let query = query.into();
        self.may_autofill =
            !std::mem::take(&mut self.deleting) && query != self.query && !query.trim().is_empty();
        self.query = query;
        self.selected = 0;
        self.scroll = 0;
        self.picked = false;
        self.ask_history();
        self.suggestions.retain_for(self.query.trim());
        self.refresh(browser);
    }

    /// Moves the highlight up or down, stopping at the ends.
    pub fn move_selection(&mut self, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        let last = self.items.len() - 1;
        self.selected = self.selected.saturating_add_signed(delta).min(last);
        self.picked = true;
        self.scroll_to_selection();
    }

    /// Highlights a shown result directly, as the pointer does. `index` counts
    /// within [`CommandBar::items`].
    pub fn select(&mut self, index: usize) {
        if index < self.items().len() {
            self.selected = self.scroll + index;
            self.picked = true;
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
        self.found.remove(url);
        self.relist(browser);
        true
    }

    /// In the closed list, the tab of the highlighted row, for ⌘⌫ to remove.
    #[must_use]
    pub fn selected_closed(&self) -> Option<TabId> {
        if self.mode != Some(CommandMode::Closed) {
            return None;
        }
        match self.items.get(self.selected).map(|i| &i.action) {
            Some(CommandAction::Reopen(tab)) => Some(*tab),
            _ => None,
        }
    }

    /// Lists the results again after one left, keeping the highlight in place.
    pub fn relist(&mut self, browser: &Browser) {
        let (selected, scroll) = (self.selected, self.scroll);
        let query = std::mem::take(&mut self.query);
        self.set_query(query, browser);
        if !self.items.is_empty() {
            self.selected = selected.min(self.items.len() - 1);
            self.scroll = scroll.min(self.selected);
            self.scroll_to_selection();
        }
    }

    /// Chooses the highlighted result and closes the bar.
    pub fn choose(&mut self) -> Option<CommandOutcome> {
        let mode = self.mode?;
        let item = self.items.get(self.selected)?.clone();
        self.close();
        Some(match (item.action, mode) {
            (CommandAction::SwitchTab(tab), _) => CommandOutcome::SwitchTab(tab),
            (CommandAction::Run(command), _) => CommandOutcome::Run(command),
            (CommandAction::Reopen(tab), _) => CommandOutcome::Reopen(tab),
            (
                CommandAction::Open(url),
                CommandMode::NewTab | CommandMode::History | CommandMode::Closed,
            ) => CommandOutcome::OpenNewTab(url),
            (CommandAction::Open(url), CommandMode::EditUrl(tab)) => {
                CommandOutcome::Navigate { tab, url }
            }
        })
    }

    /// Runs the highlighted row's second action, as Command Return does, and
    /// closes the bar. `None` when the row has none, and the bar stays open.
    pub fn choose_alternate(&mut self) -> Option<CommandOutcome> {
        let mode = self.mode?;
        let item = self.items.get(self.selected)?;
        alternate(item, mode)?;
        let CommandAction::Open(url) = item.action.clone() else {
            return None;
        };
        self.close();
        Some(match mode {
            CommandMode::EditUrl(_) => CommandOutcome::OpenNewTab(url),
            _ => CommandOutcome::OpenBackground(url),
        })
    }

    /// The history lookup the current query needs, with the store to run it on,
    /// if the chrome has not run it yet. Only used with
    /// [`CommandBar::set_deferred_history`].
    pub fn take_history_lookup(&mut self) -> Option<(Arc<HistoryStore>, HistoryQuery)> {
        let query = self.pending.take()?;
        Some((Arc::clone(self.history.as_ref()?), query))
    }

    /// History rows arrived. Dropped unless they answer the current query. Rows
    /// already shown keep their order where they can, and the highlight stays on
    /// the row the human picked.
    pub fn history_arrived(&mut self, answer: HistoryAnswer, browser: &Browser) {
        let Some(mode) = self.mode else { return };
        if answer.query != HistoryQuery::for_input(mode, &self.query) {
            tracing::trace!("stale history rows dropped");
            return;
        }
        self.found.store(answer);
        self.refresh(browser);
    }

    /// Asks for history for the current query: from the store now, or from the
    /// chrome later.
    fn ask_history(&mut self) {
        // The closed tab list reads the browser, never history.
        let Some(mode) = self.mode.filter(|m| *m != CommandMode::Closed) else {
            return;
        };
        let query = HistoryQuery::for_input(mode, &self.query);
        if self.found.answers(&query) {
            return;
        }
        if self.deferred {
            self.pending = Some(query);
        } else if let Some(history) = &self.history {
            let answer = query.run(history);
            self.found.store(answer);
        }
    }

    /// Recomputes the rows from what the bar knows now. The highlight follows
    /// the row the human picked, or stays at the top.
    fn refresh(&mut self, browser: &Browser) {
        let picked = self
            .picked
            .then(|| self.items.get(self.selected).map(|i| i.action.clone()))
            .flatten();
        let Some(mode) = self.mode else {
            self.items.clear();
            self.autofill = None;
            return;
        };
        let out = results::results(&results::Inputs {
            mode,
            query: &self.query,
            browser,
            search: &self.search,
            found: &self.found,
            suggestions: self.suggestions.list(),
            may_autofill: self.may_autofill,
            site_blocking: self.site_blocking,
        });
        self.items = out.items;
        if !self.web_panels {
            self.items.retain(|i| !is_panel_command(&i.action));
        }
        self.autofill = out.autofill;
        let at = picked.and_then(|a| self.items.iter().position(|i| i.action == a));
        match at {
            Some(i) => self.selected = i,
            None => {
                self.selected = self.selected.min(self.items.len().saturating_sub(1));
            }
        }
        self.scroll = self.scroll.min(self.selected);
        self.scroll_to_selection();
    }
}

/// True for the commands that only make sense with web panels on.
fn is_panel_command(action: &CommandAction) -> bool {
    matches!(
        action,
        CommandAction::Run(Command::AddPanel | Command::TogglePanel)
    )
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::results::PREFILL_HISTORY_SLOTS;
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
    fn panel_commands_show_only_with_panels_on() {
        let mut b = Browser::default();
        b.open_tab("https://chat.test/", "Chat");
        let panel_rows = |bar: &CommandBar| {
            bar.all_items()
                .iter()
                .filter(|i| is_panel_command(&i.action))
                .count()
        };
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("web panel", &b);
        assert_eq!(panel_rows(&bar), 0);
        bar.set_web_panels(true);
        bar.set_query("web panel", &b);
        assert_eq!(panel_rows(&bar), 2);
        bar.close();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("web panel", &b);
        assert_eq!(panel_rows(&bar), 2, "closing keeps the setting");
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
    fn a_completed_host_visited_often_is_the_page_to_load_ahead() -> anyhow::Result<()> {
        let (b, _, _) = sample();
        let history = with_history(&[("https://often.test/", "Often", 6, Visitor::Human)])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("oft", &b);
        let target = bar.ahead_target(false, false, SystemTime::now());
        let target = target.ok_or_else(|| anyhow::anyhow!("no target"))?;
        assert_eq!(target.url, "https://often.test/");
        assert!(target.load && target.connect);
        assert_eq!(bar.ahead_target(true, false, SystemTime::now()), None);
        // A search warms its engine and loads nothing.
        bar.set_query("quiet words", &b);
        let search = bar.ahead_target(false, false, SystemTime::now());
        assert!(search.is_some_and(|t| !t.load));
        Ok(())
    }

    #[test]
    fn a_search_the_engine_suggested_may_load_ahead() -> anyhow::Result<()> {
        let (b, _, _) = sample();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("weather lon", &b);
        bar.suggestions_arrived("weather lon", vec!["weather london".into()], &b);
        // Half a word the engine never offered loads nothing.
        let partial = bar.ahead_target(false, false, SystemTime::now());
        assert!(partial.is_some_and(|t| !t.load));
        bar.set_query("weather london", &b);
        let target = bar.ahead_target(false, false, SystemTime::now());
        let target = target.ok_or_else(|| anyhow::anyhow!("no target"))?;
        assert!(target.load);
        assert_eq!(
            target.url,
            SearchEngine::default().search_url("weather london")
        );
        // A bang opens another site, never loaded ahead as a search.
        bar.set_query("!gh weather london", &b);
        let bang = bar.ahead_target(false, false, SystemTime::now());
        assert!(bang.is_none_or(|t| !t.load));
        Ok(())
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
