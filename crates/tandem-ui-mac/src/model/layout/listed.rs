//! Geometry of a section that holds folders, the Pinned section or the tab
//! list: loose tabs, folders and their tabs.
//!
//! A folder's header is a row. Its tabs sit under it, indented. A folded
//! folder still shows its active tab, so you never lose the page you are on.

use tandem_core::TabId;

use super::page::Gap;
use super::split_group::place_rows;
use super::{ROW_GAP, ROW_HEIGHT, Rect, SIDEBAR_PAD, SidebarItem};
use crate::model::browser::{Section, SectionEntry, Space};
use crate::tokens::space;

/// How far tabs in a folder sit in from loose ones, `folder-indent` in the brand guide.
pub const FOLDER_INDENT: f64 = space::S16;

/// How far the aim of a gap next to a folder's end moves into the row beside
/// it, so "last in the folder" and "just after the folder" both stay reachable.
const NUDGE: f64 = ROW_HEIGHT / 4.0;

/// Lays out the unfolded `section` from `y` down. Pushes its rows and drop
/// gaps, and returns the `y` below it. `first` is the aim and line of the gap
/// above the first entry, `None` to place it just above the first row.
pub(super) fn lay_out(
    page: &Space,
    section: Section,
    first: Option<(f64, f64)>,
    mut y: f64,
    inner: f64,
    items: &mut Vec<(SidebarItem, Rect)>,
    gaps: &mut Vec<Gap>,
) -> f64 {
    let mut p = 0;
    let mut after_folder = false;
    let gap = |index, folder, aim, line, indent, top| Gap {
        section,
        index,
        folder,
        aim,
        line,
        indent,
        top,
    };
    if let Some((aim, line)) = first {
        gaps.push(gap(0, None, aim, line, 0.0, true));
    }
    for entry in page.entries(section) {
        if let SectionEntry::Tab(id) = entry
            && page.rows_at(id) == [None, None]
        {
            // Its row shows in its split's group, somewhere else.
            p += 1;
            continue;
        }
        let nudge = if after_folder { NUDGE } else { 0.0 };
        if p > 0 || first.is_none() {
            let above = if p == 0 { y - 1.0 } else { y - ROW_GAP / 2.0 };
            gaps.push(gap(p, None, above + nudge, above, 0.0, true));
        }
        after_folder = false;
        let folder = match entry {
            SectionEntry::Tab(id) => {
                y += place_rows(page, id, (SIDEBAR_PAD, y), inner, items);
                p += 1;
                continue;
            }
            SectionEntry::Folder(f) => f,
        };
        let Some(f) = page.folder(folder) else {
            continue;
        };
        let (n, folded) = (f.tabs().len(), f.is_collapsed());
        let head = Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT);
        items.push((SidebarItem::Folder(folder), head));
        // The header takes a drop into the folder: on top, or at the end when folded.
        let into = if folded { p + n } else { p };
        let line = head.max_y() + ROW_GAP / 2.0;
        gaps.push(gap(
            into,
            Some(folder),
            head.center().1,
            line,
            FOLDER_INDENT,
            false,
        ));
        y += ROW_HEIGHT + ROW_GAP;
        let shown: Vec<(usize, TabId)> = f
            .tabs()
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, t)| page.rows_at(*t) != [None, None])
            .filter(|(_, t)| !folded || page.is_on_page(*t))
            .collect();
        for (i, id) in shown {
            if !folded && i > 0 {
                let above = y - ROW_GAP / 2.0;
                gaps.push(gap(p + i, Some(folder), above, above, FOLDER_INDENT, false));
            }
            let at = (SIDEBAR_PAD + FOLDER_INDENT, y);
            y += place_rows(page, id, at, inner - FOLDER_INDENT, items);
        }
        if !folded {
            let below = y - ROW_GAP / 2.0;
            gaps.push(gap(
                p + n,
                Some(folder),
                below - NUDGE,
                below,
                FOLDER_INDENT,
                false,
            ));
            after_folder = true;
        }
        p += n;
    }
    if p > 0 {
        let below = y - ROW_GAP / 2.0;
        let nudge = if after_folder { NUDGE } else { 0.0 };
        gaps.push(gap(p, None, below + nudge, below, 0.0, true));
    }
    y
}
