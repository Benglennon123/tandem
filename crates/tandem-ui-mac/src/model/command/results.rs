//! Ranking: what the bar lists for an input, best first.
//!
//! The order is fixed by kind, so rows that arrive later fill in below rows
//! already shown rather than shuffling them:
//!
//! 1. The lead: the completed host, a tight match, or what was typed.
//! 2. Tabs, history pages, typed URLs and actions, by score.
//! 3. The typed search, when a match took the lead.
//! 4. The search engine's suggestions.

use std::collections::HashSet;
use std::time::SystemTime;

use tandem_core::TabId;
use tandem_settings::SearchEngine;

use super::super::browser::Browser;
use super::super::closed_rows::closed_items;
use super::super::fuzzy::fuzzy_match;
use super::super::history_rows::{history_item, history_items, match_history, prefill_items};
use super::super::input::{InputKind, interpret_with};
use super::actions::match_actions;
use super::autofill::{host_completion, origin};
use super::lookup::Found;
use super::suggest::{MAX_SUGGESTIONS, suggestion_items};
use super::{CommandAction, CommandItem, CommandMode, MAX_ITEMS, RowKind};

/// Rows kept for history pages when the bar opens empty, so many open tabs do
/// not crowd them out.
pub(super) const PREFILL_HISTORY_SLOTS: usize = 3;

/// Rows kept for suggestions when matches would fill the list.
const SUGGESTION_SLOTS: usize = 3;

/// Everything the ranking reads.
pub(super) struct Inputs<'a> {
    pub(super) mode: CommandMode,
    pub(super) query: &'a str,
    pub(super) browser: &'a Browser,
    pub(super) search: &'a SearchEngine,
    pub(super) found: &'a Found,
    pub(super) suggestions: &'a [String],
    /// The last edit added text, so the host may be completed inline.
    pub(super) may_autofill: bool,
    /// Whether the active tab's site blocks ads, or `None` off the web.
    pub(super) site_blocking: Option<bool>,
}

/// Rows, and the inline completion that goes with the first one.
pub(super) struct Output {
    pub(super) items: Vec<CommandItem>,
    pub(super) autofill: Option<String>,
}

/// One scored match.
struct Scored {
    score: i64,
    /// Tight enough to lead over a web search.
    strong: bool,
    /// May complete the typed host inline when it ranks first.
    completes: bool,
    item: CommandItem,
}

pub(super) fn results(input: &Inputs<'_>) -> Output {
    let rows = |items| Output {
        items,
        autofill: None,
    };
    let q = input.query.trim();
    let current = match input.mode {
        CommandMode::EditUrl(tab) => Some(tab),
        CommandMode::NewTab => None,
        CommandMode::History => return rows(history_items(&input.found.recent(q))),
        CommandMode::Closed => return rows(closed_items(input.browser, q)),
    };
    if q.is_empty() {
        return rows(prefill(input.browser, current, input.found));
    }
    // A bang names the site to search, so its search is the only row.
    if let Some(bang) = super::bang::parse(q) {
        return rows(vec![bang_item(&bang)]);
    }

    let typed = interpret_with(q, input.search);
    let typed_item = typed_item(q, &typed.url, typed.kind, input.search);
    let (mut scored, lead_action) = scored(input, q, current, &typed.url);
    scored.sort_by_key(|s| std::cmp::Reverse(s.score));

    // Complete the host inline when the best match is a page on a host that
    // starts with the input. Its root then leads.
    let autofill = scored
        .first()
        .filter(|s| input.may_autofill && s.completes && input.query == q)
        .and_then(|s| {
            let url = item_url(&s.item)?;
            Some((host_completion(q, url)?, origin(url)?))
        });
    let mut lead = None;
    if let Some((rest, root)) = &autofill {
        let top = scored.remove(0);
        lead = Some(match top.item.action {
            CommandAction::SwitchTab(_) => top.item,
            _ => {
                if item_url(&top.item) != Some(root.as_str()) {
                    scored.insert(0, top);
                }
                CommandItem {
                    action: CommandAction::Open(root.clone()),
                    title: format!("{q}{rest}"),
                    subtitle: String::new(),
                    hint: "Open",
                    agent: false,
                    kind: RowKind::Page,
                }
            }
        });
    }

    // Otherwise the typed input leads, unless it is plain text and a match is
    // tight: a tab or page first, else an action named by the input.
    let search_typed = typed.kind == InputKind::Search;
    let mut typed_last = false;
    if lead.is_none() && search_typed {
        if scored.first().is_some_and(|s| s.strong) {
            lead = Some(scored.remove(0).item);
            typed_last = true;
        } else if let Some(action) = lead_action {
            scored.retain(|s| s.item != action);
            lead = Some(action);
            typed_last = true;
        }
    }
    let mut out = Vec::with_capacity(MAX_ITEMS);
    out.push(lead.unwrap_or_else(|| typed_item.clone()));
    if out[0] != typed_item {
        // A completed host leads. What was typed waits with the searches, so
        // each kind stays together under its header.
        typed_last = true;
    }

    let suggestions = if search_typed {
        suggestion_items(q, input.suggestions, input.search)
    } else {
        Vec::new()
    };
    let tail = usize::from(typed_last) + suggestions.len().min(SUGGESTION_SLOTS);
    let room = MAX_ITEMS.saturating_sub(out.len() + tail);
    // The best matches, then each kind together under its header, best first.
    let mut middle: Vec<CommandItem> = scored.into_iter().map(|s| s.item).take(room).collect();
    middle.sort_by_key(|item| item.kind.rank());
    out.extend(middle);
    if typed_last {
        out.push(typed_item);
    }
    let room = MAX_ITEMS.saturating_sub(out.len()).min(MAX_SUGGESTIONS);
    out.extend(suggestions.into_iter().take(room));
    out.truncate(MAX_ITEMS);
    Output {
        items: out,
        autofill: autofill.map(|(rest, _)| rest),
    }
}

fn typed_item(q: &str, url: &str, kind: InputKind, search: &SearchEngine) -> CommandItem {
    match kind {
        InputKind::Url => CommandItem {
            action: CommandAction::Open(url.to_owned()),
            title: q.to_owned(),
            // No need to repeat the URL when it is exactly what was typed.
            subtitle: if url == q {
                String::new()
            } else {
                url.to_owned()
            },
            hint: "Open",
            agent: false,
            kind: RowKind::Typed,
        },
        InputKind::Search => CommandItem {
            action: CommandAction::Open(url.to_owned()),
            title: q.to_owned(),
            subtitle: match search {
                SearchEngine::Custom { .. } => "Search the web".to_owned(),
                engine => format!("Search with {}", engine.name()),
            },
            hint: "Search",
            agent: false,
            kind: RowKind::Search,
        },
    }
}

/// The lead row for a bang search. Its hint is the bang, kept in view as a badge.
fn bang_item(q: &super::bang::BangQuery) -> CommandItem {
    let name = q.bang.name;
    CommandItem {
        action: CommandAction::Open(q.url()),
        title: if q.terms.is_empty() {
            name.to_owned()
        } else {
            q.terms.clone()
        },
        subtitle: if q.terms.is_empty() {
            format!("Open {name}")
        } else {
            format!("Search {name}")
        },
        hint: q.bang.badge,
        agent: false,
        kind: RowKind::Search,
    }
}

/// Open tabs on title and host, history pages, typed URLs not already open, and
/// actions. Also the action that may lead, if the input starts its name.
fn scored(
    input: &Inputs<'_>,
    q: &str,
    current: Option<TabId>,
    typed_url: &str,
) -> (Vec<Scored>, Option<CommandItem>) {
    let browser = input.browser;
    let mut scored = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for id in browser.every_tab_ordered() {
        let Some(tab) = browser.tab(id) else { continue };
        seen.insert(tab.url.clone());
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
            scored.push(Scored {
                score: m.score,
                strong: m.is_contiguous() && q.chars().count() >= 2,
                completes: true,
                item: switch_item(id, title, tab.url.clone()),
            });
        }
    }
    seen.insert(typed_url.to_owned());
    let now = SystemTime::now();
    for entry in input.found.candidates() {
        if seen.contains(&entry.url) {
            continue;
        }
        if let Some((score, strong)) = match_history(q, entry, now) {
            seen.insert(entry.url.clone());
            // A page leads only by completing its host inline. After a delete
            // key, what was typed leads instead.
            scored.push(Scored {
                score,
                strong: false,
                completes: strong,
                item: history_item(entry),
            });
        }
    }
    for url in browser.typed_urls() {
        if seen.contains(url) {
            continue;
        }
        if let Some(m) = fuzzy_match(q, url) {
            scored.push(Scored {
                score: m.score - 4,
                strong: false,
                completes: true,
                item: CommandItem {
                    action: CommandAction::Open(url.clone()),
                    title: url.clone(),
                    subtitle: String::new(),
                    hint: "Open",
                    agent: false,
                    kind: RowKind::Page,
                },
            });
        }
    }
    let mut lead_action = None;
    for m in match_actions(q, browser, input.site_blocking) {
        if m.leads && lead_action.is_none() {
            lead_action = Some(m.item.clone());
        }
        scored.push(Scored {
            score: m.score,
            strong: false,
            completes: false,
            item: m.item,
        });
    }
    (scored, lead_action)
}

/// The URL a row opens or shows.
fn item_url(item: &CommandItem) -> Option<&str> {
    match &item.action {
        CommandAction::Open(url) => Some(url),
        CommandAction::SwitchTab(_) => Some(&item.subtitle),
        CommandAction::Run(_) | CommandAction::Reopen(_) => None,
    }
}

/// Nothing typed yet: the tabs of this space, then pages from history that are
/// not open anywhere.
fn prefill(browser: &Browser, current: Option<TabId>, found: &Found) -> Vec<CommandItem> {
    let tabs: Vec<CommandItem> = browser
        .sidebar_order()
        .into_iter()
        .filter(|id| Some(*id) != current)
        .filter_map(|id| browser.tab(id))
        .map(|t| switch_item(t.id, t.display_title(), t.url.clone()))
        .collect();
    let open: HashSet<&str> = browser
        .every_tab_ordered()
        .filter_map(|id| browser.tab(id))
        .map(|t| t.url.as_str())
        .collect();
    let pages = prefill_items(found.candidates(), &open, MAX_ITEMS);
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
        agent: false,
        kind: RowKind::Tab,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::SystemTime;

    use tandem_history::{HistoryStore, Visitor};

    use super::super::super::keys::Command;
    use super::super::{CommandBar, CommandOutcome};
    use super::*;

    fn store(visits: &[(&str, &str)]) -> anyhow::Result<Arc<HistoryStore>> {
        let history = HistoryStore::in_memory()?;
        for (url, title) in visits {
            history.record_visit(url, title, &Visitor::Human, SystemTime::now())?;
        }
        Ok(Arc::new(history))
    }

    fn deferred_bar(history: Arc<HistoryStore>) -> CommandBar {
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.set_deferred_history(true);
        bar
    }

    /// Runs the lookup the bar asked for, as the worker thread would.
    fn answer(bar: &mut CommandBar, b: &Browser) {
        if let Some((store, query)) = bar.take_history_lookup() {
            let found = query.run(&store);
            bar.history_arrived(found, b);
        }
    }

    #[test]
    fn deferred_history_arrives_later_and_stale_rows_are_dropped() -> anyhow::Result<()> {
        let b = Browser::default();
        let mut bar = deferred_bar(store(&[("https://crates.io/", "crates.io")])?);
        bar.open(CommandMode::NewTab, &b);
        answer(&mut bar, &b);
        bar.set_query("cra", &b);
        // Kept rows match the new input at once, before the lookup returns.
        assert_eq!(
            bar.items()[0].action,
            CommandAction::Open("https://crates.io/".into())
        );
        let (store, old) = bar
            .take_history_lookup()
            .ok_or(anyhow::anyhow!("no lookup"))?;
        bar.set_query("zzz", &b);
        bar.history_arrived(old.run(&store), &b);
        assert!(
            bar.all_items()
                .iter()
                .all(|i| i.action != CommandAction::Open("https://crates.io/".into())),
            "an answer for an old input is dropped"
        );
        Ok(())
    }

    #[test]
    fn arriving_rows_keep_the_picked_row_highlighted() -> anyhow::Result<()> {
        let mut b = Browser::default();
        let rust = b.open_tab("https://rust-lang.org/", "Rust");
        let mut bar = deferred_bar(store(&[("https://rustup.rs/", "rustup")])?);
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("ru", &b);
        let at = bar
            .all_items()
            .iter()
            .position(|i| i.action == CommandAction::SwitchTab(rust));
        let at = at.ok_or(anyhow::anyhow!("tab row missing"))?;
        bar.move_selection(isize::try_from(at)? + 1);
        bar.move_selection(-1);
        answer(&mut bar, &b);
        assert_eq!(
            bar.items()[bar.selected()].action,
            CommandAction::SwitchTab(rust)
        );
        Ok(())
    }

    #[test]
    fn host_is_completed_inline_and_its_root_leads() -> anyhow::Result<()> {
        let b = Browser::default();
        let history = store(&[("https://docs.rs/serde/latest", "serde docs")])?;
        let mut bar = CommandBar::default();
        bar.set_history(Some(history));
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("do", &b);
        assert_eq!(bar.autofill(), Some("cs.rs"));
        assert_eq!(bar.items()[0].title, "docs.rs");
        // The page follows its root, and what was typed waits with the searches.
        assert_eq!(
            bar.items()[1].action,
            CommandAction::Open("https://docs.rs/serde/latest".into())
        );
        let search = bar.items().iter().position(|i| i.kind == RowKind::Search);
        assert!(search.is_some_and(|i| i > 1));
        // Backspace removes the selected completion: same text, no completion.
        bar.note_deletion();
        bar.set_query("do", &b);
        assert_eq!(bar.autofill(), None);
        assert_eq!(bar.items()[0].hint, "Search");
        // Typing on completes again.
        bar.set_query("doc", &b);
        assert_eq!(bar.autofill(), Some("s.rs"));
        assert_eq!(
            bar.choose(),
            Some(CommandOutcome::OpenNewTab("https://docs.rs/".into()))
        );
        Ok(())
    }

    #[test]
    fn a_tab_completes_inline_and_still_switches() {
        let mut b = Browser::default();
        let gh = b.open_tab("https://github.com/rust-lang", "rust-lang");
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("git", &b);
        assert_eq!(bar.autofill(), Some("hub.com"));
        assert_eq!(bar.choose(), Some(CommandOutcome::SwitchTab(gh)));
    }

    #[test]
    fn actions_rank_below_strong_matches_and_run_when_chosen() {
        let mut b = Browser::default();
        let tab = b.open_tab("https://closet.test/", "Closet ideas");
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("clos", &b);
        assert_eq!(bar.items()[0].action, CommandAction::SwitchTab(tab));
        assert!(
            bar.items()
                .iter()
                .any(|i| i.action == CommandAction::Run(Command::CloseTab))
        );
        bar.set_query("copy u", &b);
        assert_eq!(bar.items()[0].title, "Copy URL");
        assert_eq!(bar.items()[0].subtitle, "⇧⌘C");
        assert_eq!(bar.choose(), Some(CommandOutcome::Run(Command::CopyUrl)));
    }

    #[test]
    fn a_bang_leads_alone_with_its_badge_and_asks_no_suggestions() {
        let b = Browser::default();
        let mut bar = CommandBar::default();
        bar.set_search_engine(SearchEngine::Kagi);
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("!gh tandem", &b);
        assert_eq!(bar.items().len(), 1);
        assert_eq!(bar.items()[0].hint, "!gh");
        assert_eq!(bar.items()[0].subtitle, "Search GitHub");
        assert_eq!(bar.suggestion_query(), None);
        assert_eq!(
            bar.choose(),
            Some(CommandOutcome::OpenNewTab(
                "https://github.com/search?q=tandem".into()
            ))
        );
    }

    #[test]
    fn suggestions_fill_in_below_and_old_ones_are_dropped() {
        let b = Browser::default();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("calm", &b);
        let (q, url) = bar.take_suggestion_request().unwrap_or_default();
        assert_eq!(q, "calm");
        assert!(url.starts_with("https://suggestqueries.google.com/"));
        assert_eq!(bar.take_suggestion_request(), None, "asked once per input");
        bar.suggestions_arrived("calm", vec!["calm browser".into(), "calm".into()], &b);
        let titles: Vec<_> = bar.items().iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["calm", "calm browser"]);
        // Typing on keeps matching suggestions until new ones come.
        bar.set_query("calm b", &b);
        assert_eq!(bar.items().len(), 2);
        bar.suggestions_arrived("calm", vec!["calm sea".into()], &b);
        assert!(bar.items().iter().all(|i| i.title != "calm sea"));
    }

    #[test]
    fn no_suggestions_for_addresses_private_windows_or_when_off() {
        let b = Browser::default();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::NewTab, &b);
        bar.set_query("example.com", &b);
        assert_eq!(bar.suggestion_query(), None);
        bar.set_query("chrome://webrtc-internals", &b);
        assert_eq!(bar.suggestion_query(), None);
        bar.set_query("calm", &b);
        bar.set_private(true);
        assert_eq!(bar.suggestion_query(), None);
        bar.set_private(false);
        bar.set_suggestions_enabled(false);
        assert_eq!(bar.suggestion_query(), None);
        bar.set_suggestions_enabled(true);
        bar.set_search_engine(SearchEngine::Kagi);
        assert_eq!(bar.suggestion_query(), None);
    }
}
