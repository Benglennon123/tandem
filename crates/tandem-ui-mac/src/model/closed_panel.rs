//! The Closed panel: the small bin in the sidebar's bottom bar opens it over the
//! tab list, like a settled list. It lists every closed tab, grouped by the space
//! it closed in, the space showing first, newest first in each.
//!
//! Each row is the tab's title, then a quiet line saying who closed it and where
//! it was, and how long ago on the right. Hovering a row shows its reopen button.
//! A click anywhere on a row reopens the tab in its own space. The panel stays
//! open, so several tabs can come back in a row. The back button or the bin
//! closes it.
//!
//! This holds whether it is open, its scroll, and the geometry. The AppKit layer
//! in `mac/controller/closed_panel.rs` draws it.

use std::time::Duration;

use tandem_core::TabId;

use super::browser::ClosedEntry;
use super::layout::{AGENT_ROW_HEIGHT, GROUP_GAP, GROUP_HEIGHT, ROW_GAP, Rect, SIDEBAR_PAD};
use crate::tokens::space;

/// Height of the panel's header: the back button, "Closed" and the count.
pub const CLOSED_HEADER: f64 = 32.0;
/// Side of the back button in the header.
pub const CLOSED_BACK: f64 = 24.0;
/// Side of a row's reopen button.
pub const CLOSED_ACTION: f64 = 20.0;
/// Width kept at a row's right for the age, or the reopen button on hover.
pub const CLOSED_AGE_WIDTH: f64 = 32.0;

/// Whether the panel is open, and how far its list is scrolled.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ClosedPanel {
    open: bool,
    scroll: f64,
}

impl ClosedPanel {
    /// True while the panel covers the tab list.
    #[must_use]
    pub fn is_open(self) -> bool {
        self.open
    }

    /// Opens or closes the panel, as the bin does. Opening starts at the top.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.scroll = 0.0;
    }

    /// Closes the panel. Returns true if it was open.
    pub fn close(&mut self) -> bool {
        std::mem::replace(&mut self.open, false)
    }

    /// How far the list is scrolled, in points from the top.
    #[must_use]
    pub fn scroll(self) -> f64 {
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
    /// A closed tab. The rect of its reopen button, in list coordinates.
    Row(TabId, Rect),
}

/// What a point in the panel lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedHit {
    /// The back button: close the panel.
    Back,
    /// A row, away from its button. A click reopens the tab.
    Row(TabId),
    /// A row's reopen button.
    Reopen(TabId),
}

impl ClosedHit {
    /// The tab a click here reopens, if any.
    #[must_use]
    pub fn tab(self) -> Option<TabId> {
        match self {
            Self::Back => None,
            Self::Row(t) | Self::Reopen(t) => Some(t),
        }
    }
}

/// Where everything in the panel goes, in the panel's flipped coordinates. List
/// lines are in list coordinates, already moved by the scroll.
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedLayout {
    /// The back button.
    pub back: Rect,
    /// "Closed".
    pub title: Rect,
    /// The count at the header's right.
    pub count: Rect,
    /// The scrolling list under the header.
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

    /// What the point `x`, `y` in panel coordinates lands on.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<ClosedHit> {
        if self.back.contains(x, y) {
            return Some(ClosedHit::Back);
        }
        if !self.list.contains(x, y) {
            return None;
        }
        let (lx, ly) = (x - self.list.x, y - self.list.y);
        self.lines.iter().find_map(|(line, rect)| match line {
            ClosedLine::Row(tab, button) if rect.contains(lx, ly) => {
                Some(if button.contains(lx, ly) {
                    ClosedHit::Reopen(*tab)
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
    let back = Rect::new(
        SIDEBAR_PAD,
        (CLOSED_HEADER - CLOSED_BACK) / 2.0,
        CLOSED_BACK,
        CLOSED_BACK,
    );
    let title_x = back.max_x() + space::S4;
    let count = Rect::new(
        width - SIDEBAR_PAD - 48.0,
        0.0,
        48.0 - space::S8,
        CLOSED_HEADER,
    );
    let title = Rect::new(title_x, 0.0, (count.x - title_x).max(0.0), CLOSED_HEADER);
    let list = Rect::new(0.0, CLOSED_HEADER, width, (height - CLOSED_HEADER).max(0.0));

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
        back,
        title,
        count,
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
    fn a_click_on_a_row_or_its_button_reopens_it() {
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
            Some(ClosedHit::Reopen(ids[1]))
        );
        assert_eq!(
            layout.hit(bx, layout.list.y + by).and_then(ClosedHit::tab),
            Some(ids[1])
        );
        let (x, y) = layout.back.center();
        assert_eq!(layout.hit(x, y), Some(ClosedHit::Back));
        assert_eq!(layout.hit(x, y).and_then(ClosedHit::tab), None);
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
        // A row scrolled up under the header is not hit through it.
        assert_ne!(
            scrolled
                .hit(40.0, CLOSED_HEADER / 2.0)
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
}
