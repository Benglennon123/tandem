//! Command bar rows that come from history: matching, scoring and wording.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use tandem_history::frecency::frecency;
use tandem_history::{HistoryEntry, HistoryStore, Visitor};

use super::command::{CommandAction, CommandItem, HISTORY_LIMIT};
use super::fuzzy::fuzzy_match;

/// Points a history suggestion gives up next to an open tab with the same match.
const HISTORY_PENALTY: i64 = 8;
/// Points per doubling of frecency. Breaks ties between similar matches.
const FRECENCY_POINTS: f64 = 2.0;

/// Score of a history suggestion: how well it matches, nudged by its frecency.
///
/// The nudge grows with the log of frecency, so it orders pages that match about
/// equally well without letting a busy site beat a much better match.
#[must_use]
pub fn history_score(fuzzy: i64, frecency: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    let nudge = ((1.0 + frecency.max(0.0)).log2() * FRECENCY_POINTS).round() as i64;
    fuzzy - HISTORY_PENALTY + nudge
}

/// Matches a history entry on its title and its address. Returns the score, and
/// whether the match is tight enough to lead over a web search: the query starts
/// the host of a page the human has visited.
pub(crate) fn match_history(q: &str, entry: &HistoryEntry, now: SystemTime) -> Option<(i64, bool)> {
    let address = short_url(&entry.url);
    let by_title = fuzzy_match(q, &entry.title);
    let by_url = fuzzy_match(q, &address);
    let strong = q.chars().count() >= 2
        && entry.human_visits > 0
        && by_url
            .as_ref()
            .is_some_and(|m| m.indices.first() == Some(&0) && m.is_contiguous());
    let best = match (by_title, by_url) {
        (Some(a), Some(b)) => a.score.max(b.score),
        (Some(a), None) => a.score,
        (None, Some(b)) => b.score,
        (None, None) => return None,
    };
    Some((history_score(best, frecency(entry, now)), strong))
}

pub(crate) fn history_item(entry: &HistoryEntry) -> CommandItem {
    let has_title = !entry.title.trim().is_empty();
    CommandItem {
        action: CommandAction::Open(entry.url.clone()),
        title: if has_title {
            entry.title.clone()
        } else {
            short_url(&entry.url)
        },
        subtitle: if has_title {
            short_url(&entry.url)
        } else {
            String::new()
        },
        hint: "Open",
    }
}

/// Pages to suggest before anything is typed: the human's most used and most
/// recent pages, best first. Leaves out `skip`, such as pages already open, and
/// pages only agents have visited.
pub(crate) fn prefill_items(
    history: Option<&HistoryStore>,
    skip: &HashSet<&str>,
    limit: usize,
) -> Vec<CommandItem> {
    let Some(history) = history else {
        return Vec::new();
    };
    let entries = history
        .candidates("", SystemTime::now())
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read history");
            Vec::new()
        });
    entries
        .iter()
        .filter(|e| e.human_visits > 0 && !skip.contains(e.url.as_str()))
        .take(limit)
        .map(history_item)
        .collect()
}

/// The history view: pages newest first, each with who visited it and when.
pub(crate) fn history_items(q: &str, history: Option<&HistoryStore>) -> Vec<CommandItem> {
    let Some(history) = history else {
        return Vec::new();
    };
    let entries = history.recent(q, HISTORY_LIMIT).unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read history");
        Vec::new()
    });
    let now = SystemTime::now();
    entries
        .iter()
        .map(|entry| {
            let who = match &entry.last_visitor {
                Visitor::Human => "you",
                Visitor::Agent(name) => name.as_str(),
            };
            let when = ago(now.duration_since(entry.last_visit).unwrap_or_default());
            let mut item = history_item(entry);
            let address = short_url(&entry.url);
            item.subtitle = format!("{address} · {who}, {when}");
            item.hint = "⌘⌫ to remove";
            item
        })
        .collect()
}

/// A URL without its scheme, `www.` or a lone trailing slash.
#[must_use]
pub fn short_url(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let rest = match rest.strip_suffix('/') {
        Some(host) if !host.contains('/') => host,
        _ => rest,
    };
    rest.to_owned()
}

/// How long ago, in words.
#[must_use]
pub fn ago(age: Duration) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match age.as_secs() {
        s if s < MINUTE => "just now".to_owned(),
        s if s < HOUR => plural(s / MINUTE, "minute"),
        s if s < DAY => plural(s / HOUR, "hour"),
        s if s < 2 * DAY => "yesterday".to_owned(),
        s if s < 14 * DAY => plural(s / DAY, "day"),
        s if s < 60 * DAY => plural(s / (7 * DAY), "week"),
        s if s < 365 * DAY => plural(s / (30 * DAY), "month"),
        s => plural(s / (365 * DAY), "year"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frecency_nudges_but_does_not_outrank_a_better_match() {
        assert!(history_score(100, 5000.0) > history_score(100, 100.0));
        assert!(history_score(100, 0.0) < history_score(100, 1.0));
        // A big frecency gap is worth less than one matched character.
        assert!(history_score(100, 100_000.0) - history_score(100, 100.0) < 16 + 12);
        assert_eq!(history_score(50, -3.0), history_score(50, 0.0));
    }

    #[test]
    fn short_urls_and_ages_read_plainly() {
        assert_eq!(short_url("https://www.github.com/"), "github.com");
        assert_eq!(short_url("https://docs.rs/serde/"), "docs.rs/serde/");
        assert_eq!(short_url("file:///tmp/a.html"), "/tmp/a.html");
        let m = |n: u64| Duration::from_secs(n * 60);
        assert_eq!(ago(m(0)), "just now");
        assert_eq!(ago(m(1)), "1 minute ago");
        assert_eq!(ago(m(150)), "2 hours ago");
        assert_eq!(ago(m(60 * 30)), "yesterday");
        assert_eq!(ago(m(60 * 24 * 5)), "5 days ago");
        assert_eq!(ago(m(60 * 24 * 21)), "3 weeks ago");
        assert_eq!(ago(m(60 * 24 * 400)), "1 year ago");
    }
}
