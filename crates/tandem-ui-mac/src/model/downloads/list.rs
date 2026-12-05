//! The Downloads card: the list the downloads button opens, above it in the
//! sidebar's tool shelf or under it in the tab strip. It holds every download
//! this session, newest first, under a line with "Open folder" and "Clear".
//!
//! Each row is the file's name, then a quiet line with its progress, size or
//! outcome. The slot at its right holds the progress ring while it runs and how
//! long ago it finished after. The row under the pointer shows its button there
//! instead: cancel, show in Finder or remove.
//!
//! This holds whether the card is open, its scroll, and the geometry. The
//! AppKit layer in `mac/controller/downloads/` draws it.

use super::{Download, DownloadId, Downloads, RowAction};
use crate::model::layout::{AGENT_ROW_HEIGHT, ROW_GAP, Rect, SIDEBAR_PAD};
use crate::tokens::space;

/// Height of the line at the list's top, with "Open folder" and "Clear".
pub const DOWNLOADS_HEADER: f64 = 24.0;
/// Width kept at a row's right for the ring, the age or the button.
pub const DOWNLOADS_SLOT: f64 = 32.0;
/// Side of a row's button.
pub const DOWNLOADS_ACTION: f64 = 20.0;
/// Width of the "Open folder" link.
pub const FOLDER_WIDTH: f64 = 88.0;
/// Width of the "Clear" link.
pub const CLEAR_WIDTH: f64 = 48.0;
/// The most of the room by the button the card takes.
pub const DOWNLOADS_SHARE: f64 = 0.6;
/// Room the empty list keeps for its line.
const EMPTY_ROOM: f64 = 64.0;

/// Whether the card is open and how far its list is scrolled.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct DownloadsCard {
    open: bool,
    scroll: f64,
}

impl DownloadsCard {
    /// True while the card shows.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the card, as the downloads button does. Opening starts
    /// at the top.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.scroll = 0.0;
    }

    /// Closes the card. Returns true if it was open.
    pub fn close(&mut self) -> bool {
        std::mem::replace(&mut self.open, false)
    }

    /// How far the list is scrolled, in points from the top.
    #[must_use]
    pub fn scroll(&self) -> f64 {
        self.scroll
    }

    /// Scrolls the list by `dy`, a scroll event's delta: positive moves the
    /// list down, back towards the top. Stays within `max`. True if it moved.
    pub fn scroll_by(&mut self, dy: f64, max: f64) -> bool {
        let next = (self.scroll - dy).clamp(0.0, max.max(0.0));
        let moved = (next - self.scroll).abs() > f64::EPSILON;
        self.scroll = next;
        moved
    }
}

/// What a point in the list lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadsHit {
    /// "Open folder": shows the Downloads folder in Finder.
    Folder,
    /// "Clear": takes every finished download off the list.
    Clear,
    /// A row, away from its button. A click opens a finished file.
    Row(DownloadId),
    /// A row's button.
    Action(DownloadId, RowAction),
}

impl DownloadsHit {
    /// The download whose row this is, if any.
    #[must_use]
    pub fn download(self) -> Option<DownloadId> {
        match self {
            Self::Row(id) | Self::Action(id, _) => Some(id),
            Self::Folder | Self::Clear => None,
        }
    }
}

/// One row's place in the list, in scrolled list coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DownloadRow {
    /// Which download.
    pub id: DownloadId,
    /// The whole row.
    pub rect: Rect,
    /// The slot at its right, for the ring or the age.
    pub slot: Rect,
    /// The button that takes the slot's place on hover.
    pub button: Rect,
    /// What the button does.
    pub action: RowAction,
}

/// Where everything in the list goes, in its flipped coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadsLayout {
    /// The "Open folder" link at the top left.
    pub folder: Rect,
    /// The "Clear" link at the top right. `None` while nothing is finished.
    pub clear: Option<Rect>,
    /// The scrolling list under the top line.
    pub list: Rect,
    /// Each row, scrolled.
    pub rows: Vec<DownloadRow>,
    /// Height of every row together, unscrolled.
    pub content: f64,
}

impl DownloadsLayout {
    /// The farthest the list scrolls.
    #[must_use]
    pub fn max_scroll(&self) -> f64 {
        (self.content - self.list.height).max(0.0)
    }

    /// What the point `x`, `y` lands on.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<DownloadsHit> {
        if self.folder.contains(x, y) {
            return Some(DownloadsHit::Folder);
        }
        if self.clear.is_some_and(|r| r.contains(x, y)) {
            return Some(DownloadsHit::Clear);
        }
        if !self.list.contains(x, y) {
            return None;
        }
        let (lx, ly) = (x - self.list.x, y - self.list.y);
        self.rows
            .iter()
            .find(|row| row.rect.contains(lx, ly))
            .map(|row| {
                if row.button.contains(lx, ly) {
                    DownloadsHit::Action(row.id, row.action)
                } else {
                    DownloadsHit::Row(row.id)
                }
            })
    }
}

/// Lays the card out for `downloads`, `width` by `height`, scrolled by
/// `scroll`.
#[must_use]
pub fn downloads_layout(
    downloads: &Downloads,
    width: f64,
    height: f64,
    scroll: f64,
) -> DownloadsLayout {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let top = space::S8;
    let folder = Rect::new(SIDEBAR_PAD, top, FOLDER_WIDTH.min(inner), DOWNLOADS_HEADER);
    let clear = downloads.has_finished().then(|| {
        Rect::new(
            SIDEBAR_PAD + inner - CLEAR_WIDTH,
            top,
            CLEAR_WIDTH,
            DOWNLOADS_HEADER,
        )
    });
    let list_top = folder.max_y() + space::S4;
    let list = Rect::new(0.0, list_top, width, (height - list_top).max(0.0));
    let mut y = 0.0;
    let mut rows = Vec::new();
    for download in downloads.all() {
        rows.push(row_at(download, inner, y));
        y += AGENT_ROW_HEIGHT + ROW_GAP;
    }
    let content = if rows.is_empty() { 0.0 } else { y - ROW_GAP };
    let mut layout = DownloadsLayout {
        folder,
        clear,
        list,
        rows,
        content,
    };
    let scroll = scroll.clamp(0.0, layout.max_scroll());
    for row in &mut layout.rows {
        row.rect.y -= scroll;
        row.slot.y -= scroll;
        row.button.y -= scroll;
    }
    layout
}

/// One row with its top at `y`, in a list `inner` wide inside the side pads.
fn row_at(download: &Download, inner: f64, y: f64) -> DownloadRow {
    let h = AGENT_ROW_HEIGHT;
    let rect = Rect::new(SIDEBAR_PAD, y, inner, h);
    let right = rect.max_x() - space::S4;
    DownloadRow {
        id: download.id,
        rect,
        slot: Rect::new(right - DOWNLOADS_SLOT, y, DOWNLOADS_SLOT, h),
        button: Rect::new(
            right - DOWNLOADS_SLOT + (DOWNLOADS_SLOT - DOWNLOADS_ACTION) / 2.0,
            y + (h - DOWNLOADS_ACTION) / 2.0,
            DOWNLOADS_ACTION,
            DOWNLOADS_ACTION,
        ),
        action: download.action(),
    }
}

/// The card's height: all of it when it fits in [`DOWNLOADS_SHARE`] of
/// `room`, the height beside the button, else that share, with the rest
/// scrolling.
#[must_use]
pub fn downloads_height(downloads: &Downloads, width: f64, room: f64) -> f64 {
    let layout = downloads_layout(downloads, width, 0.0, 0.0);
    let content = if downloads.is_empty() {
        EMPTY_ROOM
    } else {
        layout.content
    };
    let whole = layout.list.y + content + space::S8;
    whole.min(room * DOWNLOADS_SHARE).max(0.0).round()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::SystemTime;

    use super::super::{DownloadStatus, DownloadUpdate};
    use super::*;

    fn with(statuses: &[DownloadStatus]) -> Downloads {
        let mut d = Downloads::default();
        for (i, status) in statuses.iter().enumerate() {
            let id = u32::try_from(i).unwrap_or_default() + 1;
            d.apply(
                DownloadUpdate {
                    id: DownloadId(id),
                    path: PathBuf::from(format!("/Users/me/Downloads/f{id}.zip")),
                    received: 1,
                    total: Some(2),
                    status: *status,
                },
                None,
                SystemTime::UNIX_EPOCH,
            );
        }
        d
    }

    #[test]
    fn lists_every_download_newest_first() {
        let d = with(&[DownloadStatus::Done; 6]);
        let layout = downloads_layout(&d, 260.0, 2_000.0, 0.0);
        let ids: Vec<u32> = layout.rows.iter().map(|r| r.id.0).collect();
        assert_eq!(ids, [6, 5, 4, 3, 2, 1]);
        assert_eq!(layout.max_scroll(), 0.0);
    }

    #[test]
    fn rows_line_up_with_the_tab_list() {
        let d = with(&[DownloadStatus::InProgress]);
        let layout = downloads_layout(&d, 260.0, 400.0, 0.0);
        let row = layout.rows[0];
        assert_eq!(row.rect.x, SIDEBAR_PAD);
        assert_eq!(row.rect.width, 260.0 - 2.0 * SIDEBAR_PAD);
        assert_eq!(row.rect.height, AGENT_ROW_HEIGHT);
        assert!(row.rect.contains(row.slot.x + 1.0, row.slot.y + 1.0));
        assert!(
            row.slot
                .contains(row.button.center().0, row.button.center().1)
        );
    }

    #[test]
    fn clicks_land_on_rows_buttons_and_links() {
        let d = with(&[DownloadStatus::Done, DownloadStatus::InProgress]);
        let layout = downloads_layout(&d, 260.0, 400.0, 0.0);
        let list = layout.list;
        let first = layout.rows[0];
        assert_eq!(first.action, RowAction::Cancel);
        assert_eq!(
            layout.hit(list.x + first.rect.x + 4.0, list.y + first.rect.y + 4.0),
            Some(DownloadsHit::Row(DownloadId(2)))
        );
        let (bx, by) = first.button.center();
        assert_eq!(
            layout.hit(list.x + bx, list.y + by),
            Some(DownloadsHit::Action(DownloadId(2), RowAction::Cancel))
        );
        let (fx, fy) = layout.folder.center();
        assert_eq!(layout.hit(fx, fy), Some(DownloadsHit::Folder));
        let (cx, cy) = layout.clear.map(|r| r.center()).unwrap_or_default();
        assert_eq!(layout.hit(cx, cy), Some(DownloadsHit::Clear));
    }

    #[test]
    fn no_clear_while_everything_runs() {
        let d = with(&[DownloadStatus::InProgress]);
        assert!(downloads_layout(&d, 260.0, 400.0, 0.0).clear.is_none());
    }

    #[test]
    fn a_long_list_takes_its_share_and_scrolls() {
        let d = with(&[DownloadStatus::Done; 30]);
        let height = downloads_height(&d, 260.0, 500.0);
        assert_eq!(height, 300.0);
        let layout = downloads_layout(&d, 260.0, height, 1e9);
        assert!(layout.max_scroll() > 0.0);
        // Scrolled to the end, the last row's bottom meets the list's.
        let last = layout
            .rows
            .last()
            .map(|r| r.rect.max_y())
            .unwrap_or_default();
        assert!((last - layout.list.height).abs() < 1e-9);
    }

    #[test]
    fn a_short_list_takes_only_its_rows() {
        let d = with(&[DownloadStatus::Done; 2]);
        let height = downloads_height(&d, 260.0, 2_000.0);
        let layout = downloads_layout(&d, 260.0, height, 0.0);
        assert_eq!(layout.max_scroll(), 0.0);
        assert!(height < 200.0);
    }

    #[test]
    fn scrolling_stays_in_bounds_and_toggling_starts_at_the_top() {
        let mut panel = DownloadsCard::default();
        panel.toggle();
        assert!(panel.is_open());
        assert!(panel.scroll_by(-50.0, 30.0));
        assert_eq!(panel.scroll(), 30.0);
        assert!(!panel.scroll_by(-10.0, 30.0));
        panel.toggle();
        panel.toggle();
        assert_eq!(panel.scroll(), 0.0);
        assert!(panel.close());
        assert!(!panel.close());
    }
}
