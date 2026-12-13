//! The Closed list: the Closed row at the bottom of the tab list unfolds it
//! upward, like a settled list, and the tabs above give it room. It lists every
//! closed tab, grouped by the space it closed in, the space showing first, newest
//! first in each. A search field at its top narrows it by title, site or space.
//! The row is its header, so the list has none of its own.
//!
//! Each row is the tab's title, then a quiet line saying who closed it and where
//! it was, and how long ago on the right. One row at a time is highlighted: the
//! one under the pointer, or the one Up and Down moved to. The highlighted row
//! shows its remove button in place of the age, and Return reopens it. While a
//! search finds anything and nothing else is highlighted, the first match is.
//! A click anywhere else on a row reopens the tab in its own space. The panel
//! stays open, so several tabs can come back in a row. The remove button, or
//! ⌘⌫ on the highlighted row, forgets the tab instead. The Closed row folds it
//! away.
//!
//! This holds whether it is open, its scroll, and the geometry. The AppKit layer
//! in `mac/controller/closed/` draws it.

use std::time::Duration;

use tandem_core::TabId;

use super::browser::ClosedEntry;
use super::layout::{
    AGENT_ROW_HEIGHT, GROUP_GAP, GROUP_HEIGHT, ROW_GAP, ROW_HEIGHT, Rect, SIDEBAR_PAD,
};
use crate::tokens::space;

/// Side of a row's remove button.
pub const CLOSED_ACTION: f64 = 20.0;
/// Width kept at a row's right for the age, or the remove button on hover.
pub const CLOSED_AGE_WIDTH: f64 = 32.0;
/// Height of the search field at the list's top.
pub const CLOSED_SEARCH: f64 = 28.0;
/// The most of the tab list's room the unfolded list takes.
pub const CLOSED_SHARE: f64 = 0.6;
/// Room the empty list keeps for its line.
const EMPTY_ROOM: f64 = 64.0;
/// Height of the Closed row at the bottom of the tab list.
pub const CLOSED_ROW: f64 = ROW_HEIGHT;
/// Placeholder in the search field.
pub const SEARCH_PLACEHOLDER: &str = "Search closed tabs";

/// Whether the panel is open, what it is searched for, and how far its list is
/// scrolled.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ClosedPanel {
    open: bool,
    scroll: f64,
    query: String,
    /// The highlighted row, by its place among the entries the search lets through.
    highlight: Option<usize>,
}

impl ClosedPanel {
    /// True while the panel covers the tab list.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the panel, as the Closed row does. Opening starts at the
    /// top, with an empty search.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.scroll = 0.0;
        self.query.clear();
        self.highlight = None;
    }

    /// The highlighted row among `len` found entries: the one picked, or the
    /// first match while searching.
    #[must_use]
    pub fn highlighted(&self, len: usize) -> Option<usize> {
        self.highlight
            .filter(|i| *i < len)
            .or_else(|| (!self.query.is_empty() && len > 0).then_some(0))
    }

    /// Highlights the row under the pointer, or none. True if it changed.
    pub fn hover(&mut self, row: Option<usize>) -> bool {
        std::mem::replace(&mut self.highlight, row) != row
    }

    /// Moves the highlight down or up one row among `len` found entries, as the
    /// arrow keys do. It stops at either end. With none highlighted, Down starts
    /// at the top and Up at the bottom. Returns the new highlight.
    pub fn step(&mut self, down: bool, len: usize) -> Option<usize> {
        let last = len.checked_sub(1)?;
        let next = match (self.highlighted(len), down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(i), true) => (i + 1).min(last),
            (Some(i), false) => i.saturating_sub(1),
        };
        self.highlight = Some(next);
        Some(next)
    }

    /// Scrolls just enough to show the band `top` to `bottom`, in scrolled list
    /// coordinates, in a list `height` tall. True if it moved.
    pub fn reveal(&mut self, top: f64, bottom: f64, height: f64) -> bool {
        let by = if top < 0.0 {
            top
        } else if bottom > height {
            (bottom - height).min(top)
        } else {
            return false;
        };
        self.scroll = (self.scroll + by).max(0.0);
        true
    }

    /// What the search field holds.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Sets the search, and goes back to the top of the list. True if it changed.
    pub fn set_query(&mut self, query: &str) -> bool {
        if self.query == query {
            return false;
        }
        query.clone_into(&mut self.query);
        self.scroll = 0.0;
        self.highlight = None;
        true
    }

    /// The entries the search lets through, in order.
    #[must_use]
    pub fn filter(&self, entries: Vec<ClosedEntry>) -> Vec<ClosedEntry> {
        entries
            .into_iter()
            .filter(|e| matches(e, &self.query))
            .collect()
    }

    /// Closes the panel. Returns true if it was open.
    pub fn close(&mut self) -> bool {
        std::mem::replace(&mut self.open, false)
    }

    /// How far the list is scrolled, in points from the top.
    #[must_use]
    pub fn scroll(&self) -> f64 {
        self.scroll
    }

    /// Scrolls the list by `dy`, a scroll event's delta: positive moves the
    /// list down, back towards the top. Stays within `max`. Returns true if it moved.
    pub fn scroll_by(&mut self, dy: f64, max: f64) -> bool {
        let next = (self.scroll - dy).clamp(0.0, max.max(0.0));
        let moved = (next - self.scroll).abs() > f64::EPSILON;
        self.scroll = next;
        moved
    }
}

/// One line of the list: a space's name over its closed tabs, or a tab.
#[derive(Debug, Clone, PartialEq)]
pub enum ClosedLine {
    /// A group header, the name of the space the tabs below closed in.
    Group(String),
    /// A closed tab. The rect of its remove button, in list coordinates.
    Row(TabId, Rect),
}

/// What a point in the panel lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedHit {
    /// A row, away from its button. A click reopens the tab.
    Row(TabId),
    /// A row's remove button. A click forgets the tab.
    Remove(TabId),
}

impl ClosedHit {
    /// The tab whose row this is, if any.
    #[must_use]
    pub fn tab(self) -> Option<TabId> {
        match self {
            Self::Row(t) | Self::Remove(t) => Some(t),
        }
    }
}

/// Where everything in the panel goes, in the panel's flipped coordinates. List
/// lines are in list coordinates, already moved by the scroll.
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedLayout {
    /// The search field at the top.
    pub search: Rect,
    /// The scrolling list under the search field.
    pub list: Rect,
    /// Each line and its rect in the list, scrolled.
    pub lines: Vec<(ClosedLine, Rect)>,
    /// Height of everything in the list, unscrolled.
    pub content: f64,
}

impl ClosedLayout {
    /// The farthest the list scrolls.
    #[must_use]
    pub fn max_scroll(&self) -> f64 {
        (self.content - self.list.height).max(0.0)
    }

    /// The rect of the `index`th row, in scrolled list coordinates.
    #[must_use]
    pub fn row_rect(&self, index: usize) -> Option<Rect> {
        self.lines
            .iter()
            .filter(|(line, _)| matches!(line, ClosedLine::Row(..)))
            .nth(index)
            .map(|(_, rect)| *rect)
    }

    /// The tab of the `index`th row.
    #[must_use]
    pub fn row_tab(&self, index: usize) -> Option<TabId> {
        self.lines
            .iter()
            .filter_map(|(line, _)| match line {
                ClosedLine::Row(t, _) => Some(*t),
                ClosedLine::Group(_) => None,
            })
            .nth(index)
    }

    /// The place among the rows of `tab`'s row.
    #[must_use]
    pub fn row_index(&self, tab: TabId) -> Option<usize> {
        self.lines
            .iter()
            .filter_map(|(line, _)| match line {
                ClosedLine::Row(t, _) => Some(*t),
                ClosedLine::Group(_) => None,
            })
            .position(|t| t == tab)
    }

    /// What the point `x`, `y` in panel coordinates lands on.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<ClosedHit> {
        if !self.list.contains(x, y) {
            return None;
        }
        let (lx, ly) = (x - self.list.x, y - self.list.y);
        self.lines.iter().find_map(|(line, rect)| match line {
            ClosedLine::Row(tab, button) if rect.contains(lx, ly) => {
                Some(if button.contains(lx, ly) {
                    ClosedHit::Remove(*tab)
                } else {
                    ClosedHit::Row(*tab)
                })
            }
            _ => None,
        })
    }
}

/// Lays the panel out for `entries`, in a panel `width` by `height`, scrolled by
/// `scroll`. Entries come in [`super::Browser::closed_entries`] order.
#[must_use]
pub fn closed_layout(
    entries: &[ClosedEntry],
    width: f64,
    height: f64,
    scroll: f64,
) -> ClosedLayout {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let search = Rect::new(SIDEBAR_PAD, space::S8, inner, CLOSED_SEARCH);
    let top = search.max_y() + space::S4;
    let list = Rect::new(0.0, top, width, (height - top).max(0.0));

    let mut lines = Vec::new();
    let mut y = space::S4;
    for (name, group) in groups(entries) {
        lines.push((
            ClosedLine::Group(name),
            Rect::new(SIDEBAR_PAD, y, inner, GROUP_HEIGHT),
        ));
        y += GROUP_HEIGHT;
        for entry in group {
            let row = Rect::new(SIDEBAR_PAD, y, inner, AGENT_ROW_HEIGHT);
            let button = Rect::new(
                row.max_x() - space::S8 - CLOSED_ACTION,
                y + (AGENT_ROW_HEIGHT - CLOSED_ACTION) / 2.0,
                CLOSED_ACTION,
                CLOSED_ACTION,
            );
            lines.push((ClosedLine::Row(entry.tab, button), row));
            y += AGENT_ROW_HEIGHT + ROW_GAP;
        }
        y += GROUP_GAP;
    }
    let mut layout = ClosedLayout {
        search,
        list,
        lines,
        content: y,
    };
    let scroll = scroll.clamp(0.0, layout.max_scroll());
    for (line, rect) in &mut layout.lines {
        rect.y -= scroll;
        if let ClosedLine::Row(_, button) = line {
            button.y -= scroll;
        }
    }
    layout
}

/// The entries in groups by space, in the order they first appear: the space
/// showing first, as [`super::Browser::closed_entries`] puts it.
fn groups(entries: &[ClosedEntry]) -> Vec<(String, Vec<&ClosedEntry>)> {
    let mut out: Vec<(String, Vec<&ClosedEntry>)> = Vec::new();
    for entry in entries {
        let name = entry
            .space_name
            .clone()
            .unwrap_or_else(|| "Other".to_owned());
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some((_, list)) => list.push(entry),
            None => out.push((name, vec![entry])),
        }
    }
    out
}

/// The quiet line under a closed tab's title: who closed it and the site. The
/// space shows in the group header, so it is left out here.
#[must_use]
pub fn row_line(entry: &ClosedEntry) -> String {
    use super::browser::ClosedBy;
    match &entry.by {
        ClosedBy::You => entry.host.clone(),
        ClosedBy::Archive => format!("archived · {}", entry.host),
        ClosedBy::Agent(name) => format!("{name} · closed · {}", entry.host),
    }
}

/// How long ago, short: "now", "5m", "3h", "2d".
#[must_use]
pub fn ago(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    match secs {
        0..60 => "now".to_owned(),
        60..3_600 => format!("{}m", secs / 60),
        3_600..86_400 => format!("{}h", secs / 3_600),
        _ => format!("{}d", secs / 86_400),
    }
}

/// The unfolded list's height: all of it when it fits in [`CLOSED_SHARE`] of
/// `room`, the tab list's height, else that share, with the rest scrolling.
#[must_use]
pub fn closed_height(entries: &[ClosedEntry], width: f64, room: f64) -> f64 {
    let layout = closed_layout(entries, width, 0.0, 0.0);
    let content = if entries.is_empty() {
        EMPTY_ROOM
    } else {
        layout.content
    };
    let whole = layout.list.y + content + space::S8;
    whole.min(room * CLOSED_SHARE).max(0.0).round()
}

/// True when `query` finds `entry`: every word, in any case, is in its title,
/// site, address or space. An empty search finds everything.
#[must_use]
pub fn matches(entry: &ClosedEntry, query: &str) -> bool {
    let hay = format!(
        "{} {} {} {}",
        entry.title,
        entry.host,
        entry.url,
        entry.space_name.as_deref().unwrap_or_default()
    )
    .to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| hay.contains(word))
}

/// What the empty list says: nothing closed, or nothing found.
#[must_use]
pub fn empty_label(searching: bool) -> &'static str {
    if searching {
        "No closed tabs match"
    } else {
        "Nothing closed yet"
    }
}

/// The Closed row at the bottom of the tab list, its bottom at `bottom`, or
/// `None` when it does not show. It shows while any tab is closed, or while the
/// panel is open so it can close it again.
#[must_use]
pub fn closed_row(width: f64, bottom: f64, closed: usize, open: bool) -> Option<Rect> {
    (closed > 0 || open).then(|| {
        Rect::new(
            SIDEBAR_PAD,
            bottom - CLOSED_ROW,
            (width - 2.0 * SIDEBAR_PAD).max(0.0),
            CLOSED_ROW,
        )
    })
}

/// The count in the header: how many tabs are closed.
#[must_use]
pub fn count_label(n: usize) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;

    fn browser() -> (Browser, Vec<TabId>) {
        let mut b = Browser::new("Personal");
        let a = b.open_tab("https://a.test/", "A");
        let c = b.open_tab("https://c.test/", "C");
        b.close(a).unwrap();
        b.add_space("Work");
        assert!(b.switch_space(1));
        let w = b.open_tab("https://w.test/", "W");
        b.close(w).unwrap();
        assert!(b.switch_space(0));
        b.close(c).unwrap();
        (b, vec![a, c, w])
    }

    fn rows(layout: &ClosedLayout) -> Vec<TabId> {
        layout
            .lines
            .iter()
            .filter_map(|(l, _)| match l {
                ClosedLine::Row(t, _) => Some(*t),
                ClosedLine::Group(_) => None,
            })
            .collect()
    }

    fn group_names(layout: &ClosedLayout) -> Vec<String> {
        layout
            .lines
            .iter()
            .filter_map(|(l, _)| match l {
                ClosedLine::Group(n) => Some(n.clone()),
                ClosedLine::Row(..) => None,
            })
            .collect()
    }

    #[test]
    fn the_bin_toggles_and_opening_starts_at_the_top() {
        let mut p = ClosedPanel::default();
        assert!(!p.is_open());
        p.toggle();
        assert!(p.is_open());
        assert!(p.scroll_by(-50.0, 100.0));
        assert!((p.scroll() - 50.0).abs() < 1e-9);
        assert!(p.close());
        assert!(!p.close());
        p.toggle();
        assert!(p.scroll().abs() < 1e-9);
    }

    #[test]
    fn search_finds_every_word_in_title_site_or_space() {
        let (b, ids) = browser();
        let mut p = ClosedPanel::default();
        p.toggle();
        assert_eq!(p.filter(b.closed_entries()).len(), 3, "empty finds all");
        assert!(p.set_query("w.TEST"));
        assert!(!p.set_query("w.TEST"), "the same search is no change");
        let found: Vec<_> = p.filter(b.closed_entries()).iter().map(|e| e.tab).collect();
        assert_eq!(found, [ids[2]]);
        p.set_query("work w");
        assert_eq!(
            p.filter(b.closed_entries()).len(),
            1,
            "words match the space too"
        );
        p.set_query("nowhere");
        assert!(p.filter(b.closed_entries()).is_empty());
        assert_eq!(empty_label(true), "No closed tabs match");
        p.toggle();
        p.toggle();
        assert_eq!(p.query(), "", "opening again starts a new search");
    }

    #[test]
    fn the_closed_row_shows_while_tabs_are_closed_or_the_panel_is_open() {
        assert_eq!(closed_row(240.0, 700.0, 0, false), None);
        let row = closed_row(240.0, 700.0, 3, false).unwrap();
        assert!((row.max_y() - 700.0).abs() < 1e-9);
        assert!((row.height - CLOSED_ROW).abs() < 1e-9);
        assert!((row.x - SIDEBAR_PAD).abs() < 1e-9);
        assert!(closed_row(240.0, 700.0, 0, true).is_some());
    }

    #[test]
    fn the_list_starts_under_the_search_field() {
        let (b, _) = browser();
        let layout = closed_layout(&b.closed_entries(), 240.0, 600.0, 0.0);
        assert!(layout.search.y > 0.0, "the search sits at the top");
        assert!(layout.list.y >= layout.search.max_y());
    }

    #[test]
    fn scrolling_stays_in_range() {
        let mut p = ClosedPanel::default();
        assert!(!p.scroll_by(30.0, 100.0), "already at the top");
        assert!(p.scroll_by(-500.0, 100.0));
        assert!((p.scroll() - 100.0).abs() < 1e-9);
        assert!(!p.scroll_by(-10.0, 100.0));
    }

    #[test]
    fn groups_by_space_this_one_first_newest_first() {
        let (b, ids) = browser();
        let layout = closed_layout(&b.closed_entries(), 240.0, 600.0, 0.0);
        assert_eq!(group_names(&layout), ["Personal", "Work"]);
        assert_eq!(rows(&layout), vec![ids[1], ids[0], ids[2]]);
        assert!(layout.max_scroll().abs() < 1e-9, "three rows fit");
    }

    #[test]
    fn a_click_on_a_row_reopens_it_and_its_button_removes_it() {
        let (b, ids) = browser();
        let layout = closed_layout(&b.closed_entries(), 240.0, 600.0, 0.0);
        let (_, first) = &layout.lines[1];
        let y = layout.list.y + first.center().1;
        assert_eq!(layout.hit(40.0, y), Some(ClosedHit::Row(ids[1])));
        let ClosedLine::Row(_, button) = &layout.lines[1].0 else {
            panic!("a row follows the header");
        };
        let (bx, by) = button.center();
        assert_eq!(
            layout.hit(bx, layout.list.y + by),
            Some(ClosedHit::Remove(ids[1]))
        );
        assert_eq!(
            layout.hit(bx, layout.list.y + by).and_then(ClosedHit::tab),
            Some(ids[1])
        );
        let (x, y) = layout.search.center();
        assert_eq!(layout.hit(x, y), None, "the search is not a row");
    }

    #[test]
    fn the_list_unfolds_to_its_content_up_to_a_share_of_the_room() {
        let (b, _) = browser();
        let entries = b.closed_entries();
        let short = closed_height(&entries, 240.0, 1000.0);
        let layout = closed_layout(&entries, 240.0, short, 0.0);
        assert!(short < 1000.0 * CLOSED_SHARE, "three tabs fit");
        assert!(layout.max_scroll() < 1.0, "so nothing scrolls");
        let tight = closed_height(&entries, 240.0, 200.0);
        assert!(
            (tight - 200.0 * CLOSED_SHARE).abs() < 1.0,
            "the tabs keep the rest"
        );
        assert!(
            closed_height(&[], 240.0, 1000.0) > CLOSED_SEARCH,
            "room to say it is empty"
        );
    }

    #[test]
    fn a_long_list_scrolls_and_rows_above_the_list_miss() {
        let mut b = Browser::new("Personal");
        let tabs: Vec<_> = (0..20)
            .map(|i| b.open_tab(format!("https://s{i}.test/"), format!("S{i}")))
            .collect();
        b.close_many(&tabs);
        let entries = b.closed_entries();
        let top = closed_layout(&entries, 240.0, 300.0, 0.0);
        assert!(top.max_scroll() > 0.0);
        let scrolled = closed_layout(&entries, 240.0, 300.0, 10_000.0);
        let last = scrolled
            .lines
            .last()
            .map(|(_, r)| r.max_y())
            .unwrap_or_default();
        assert!(last <= scrolled.list.height, "the end comes into view");
        // A row scrolled up under the search is not hit through it.
        assert_ne!(
            scrolled
                .hit(40.0, scrolled.search.center().1)
                .and_then(ClosedHit::tab),
            Some(tabs[19])
        );
    }

    #[test]
    fn row_lines_say_who_closed_it() {
        let mut b = Browser::new("Personal");
        let mine = b.open_tab("https://www.mine.test/", "Mine");
        b.close(mine).unwrap();
        let old = b.open_tab("https://old.test/", "Old");
        b.close(old).unwrap();
        b.mark_archived(&[old]);
        let theirs = b.open_agent_tab("claude", "https://a.test/", "A");
        b.close(theirs).unwrap();
        b.mark_closed_by_agent(theirs);
        let lines: Vec<_> = b.closed_entries().iter().map(row_line).collect();
        assert_eq!(
            lines,
            [
                "claude · closed · a.test",
                "archived · old.test",
                "mine.test"
            ]
        );
    }

    #[test]
    fn ages_are_short() {
        assert_eq!(ago(Duration::from_secs(5)), "now");
        assert_eq!(ago(Duration::from_secs(5 * 60)), "5m");
        assert_eq!(ago(Duration::from_secs(3 * 3_600)), "3h");
        assert_eq!(ago(Duration::from_secs(2 * 86_400)), "2d");
        assert_eq!(count_label(0), "");
        assert_eq!(count_label(12), "12");
    }

    #[test]
    fn keys_move_the_highlight_and_stop_at_the_ends() {
        let mut p = ClosedPanel::default();
        p.toggle();
        assert_eq!(p.highlighted(3), None, "nothing until a key or the pointer");
        assert_eq!(p.step(true, 3), Some(0));
        assert_eq!(p.step(true, 3), Some(1));
        assert_eq!(p.step(true, 3), Some(2));
        assert_eq!(p.step(true, 3), Some(2), "stops at the bottom");
        assert_eq!(p.step(false, 3), Some(1));
        assert_eq!(p.step(false, 0), None, "nothing to move through");
        p.toggle();
        p.toggle();
        assert_eq!(p.step(false, 3), Some(2), "Up starts at the bottom");
    }

    #[test]
    fn a_search_highlights_its_first_match_and_the_pointer_wins() {
        let mut p = ClosedPanel::default();
        p.toggle();
        p.step(true, 3);
        p.step(true, 3);
        p.set_query("a");
        assert_eq!(p.highlighted(3), Some(0), "a new search starts at the top");
        assert_eq!(p.highlighted(0), None, "nothing found, nothing lit");
        assert!(p.hover(Some(2)));
        assert!(!p.hover(Some(2)));
        assert_eq!(p.highlighted(3), Some(2));
        assert_eq!(p.highlighted(2), Some(0), "a row gone falls back");
        assert!(p.hover(None));
        assert_eq!(p.highlighted(3), Some(0));
    }

    #[test]
    fn a_highlighted_row_out_of_view_scrolls_in() {
        let mut b = Browser::new("Personal");
        let tabs: Vec<_> = (0..20)
            .map(|i| b.open_tab(format!("https://s{i}.test/"), format!("S{i}")))
            .collect();
        b.close_many(&tabs);
        let entries = b.closed_entries();
        let mut p = ClosedPanel::default();
        p.toggle();
        let layout = closed_layout(&entries, 240.0, 300.0, p.scroll());
        let last = layout.row_rect(19).unwrap();
        assert!(last.max_y() > layout.list.height);
        assert!(p.reveal(last.y, last.max_y(), layout.list.height));
        let layout = closed_layout(&entries, 240.0, 300.0, p.scroll());
        let last = layout.row_rect(19).unwrap();
        assert!(
            (last.max_y() - layout.list.height).abs() < 1e-9,
            "just in view"
        );
        assert!(!p.reveal(last.y, last.max_y(), layout.list.height));
        let first = layout.row_rect(0).unwrap();
        assert!(p.reveal(first.y, first.max_y(), layout.list.height));
        assert_eq!(layout.row_index(tabs[19]), Some(0), "newest first");
    }
}
