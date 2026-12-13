//! Command bar rows for the recently closed list: one per closed tab, filtered
//! by what is typed.
//!
//! The list keeps the browser's order, the space showing first and newest first,
//! so a row never jumps as you type. Typing only hides rows that do not match.

use super::browser::{Browser, ClosedEntry};
use super::command::{CommandAction, CommandItem, RowKind};
use super::fuzzy::fuzzy_match;

/// The rows for the recently closed list, for the trimmed query `q`.
pub(crate) fn closed_items(browser: &Browser, q: &str) -> Vec<CommandItem> {
    browser
        .closed_entries()
        .iter()
        .filter(|e| matches(q, e))
        .map(closed_item)
        .collect()
}

/// True when `q` is empty or matches the entry's title, URL or space.
fn matches(q: &str, entry: &ClosedEntry) -> bool {
    q.is_empty()
        || fuzzy_match(q, &entry.title).is_some()
        || fuzzy_match(q, &entry.url).is_some()
        || entry
            .space_name
            .as_deref()
            .is_some_and(|s| fuzzy_match(q, s).is_some())
}

fn closed_item(entry: &ClosedEntry) -> CommandItem {
    CommandItem {
        action: CommandAction::Reopen(entry.tab),
        title: entry.title.clone(),
        subtitle: entry.subtitle(),
        hint: "Reopen",
        agent: entry.by_agent(),
        kind: RowKind::Closed,
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::TabId;

    use super::*;
    use crate::model::{CommandBar, CommandMode, CommandOutcome};

    fn closed_three() -> (Browser, Vec<TabId>) {
        let mut b = Browser::new("Home");
        let ids: Vec<TabId> = [
            ("https://github.com/", "GitHub"),
            ("https://docs.rs/", "Docs.rs"),
        ]
        .iter()
        .map(|(u, t)| b.open_tab(*u, *t))
        .collect();
        let agent = b.open_agent_tab("claude", "https://news.test/", "News");
        b.close(ids[0]).unwrap();
        b.close(ids[1]).unwrap();
        b.close(agent).unwrap();
        b.mark_closed_by_agent(agent);
        (b, vec![ids[0], ids[1], agent])
    }

    #[test]
    fn lists_every_closed_tab_newest_first_with_the_agents_marked() {
        let (b, ids) = closed_three();
        let rows = closed_items(&b, "");
        let actions: Vec<_> = rows.iter().map(|r| r.action.clone()).collect();
        assert_eq!(
            actions,
            vec![
                CommandAction::Reopen(ids[2]),
                CommandAction::Reopen(ids[1]),
                CommandAction::Reopen(ids[0]),
            ]
        );
        assert!(rows[0].agent);
        assert_eq!(rows[0].subtitle, "claude · closed · news.test");
        assert!(!rows[1].agent && !rows[2].agent);
        assert!(rows.iter().all(|r| r.hint == "Reopen"));
    }

    #[test]
    fn typing_filters_and_keeps_the_order() {
        let (b, ids) = closed_three();
        let rows = closed_items(&b, "git");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, CommandAction::Reopen(ids[0]));
        assert!(closed_items(&b, "zzzz").is_empty());
    }

    #[test]
    fn the_bar_reopens_the_picked_tab_and_never_searches() {
        let (b, ids) = closed_three();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::Closed, &b);
        assert_eq!(bar.placeholder(), "Search closed tabs");
        assert_eq!(bar.items().len(), 3);
        bar.set_query("docs", &b);
        assert!(bar.items().iter().all(|i| i.hint != "Search"));
        assert_eq!(bar.suggestion_query(), None);
        assert_eq!(bar.choose(), Some(CommandOutcome::Reopen(ids[1])));
    }

    #[test]
    fn cmd_delete_removes_the_highlighted_tab_and_keeps_the_place() {
        let (mut b, ids) = closed_three();
        let mut bar = CommandBar::default();
        bar.open(CommandMode::Closed, &b);
        bar.move_selection(1);
        let tab = bar.selected_closed();
        assert_eq!(tab, Some(ids[1]));
        assert!(b.forget_closed(ids[1]));
        bar.relist(&b);
        assert_eq!(bar.items().len(), 2);
        assert_eq!(
            bar.selected_closed(),
            Some(ids[0]),
            "the next row takes its place"
        );

        // Other lists have no closed tab to remove.
        bar.open(CommandMode::NewTab, &b);
        assert_eq!(bar.selected_closed(), None);
    }

    #[test]
    fn an_empty_list_says_so() {
        let b = Browser::new("Home");
        let mut bar = CommandBar::default();
        bar.open(CommandMode::Closed, &b);
        assert!(bar.items().is_empty());
        assert_eq!(bar.placeholder(), "Nothing closed yet");
    }
}
