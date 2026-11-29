//! Downloads as the chrome shows them: progress, who started each one, and the
//! shelf at the bottom of the sidebar that lists them.
//!
//! Plain data. The app feeds in [`DownloadUpdate`]s from the engine. The AppKit
//! layer draws [`Downloads::shown`] at the rects [`shelf_layout`] gives.

use std::path::{Path, PathBuf};

use tandem_core::Control;

use super::browser::Tab;
use super::layout::{BOTTOM_BAR_HEIGHT, ROW_GAP, Rect, SIDEBAR_PAD};
use crate::tokens::space;

/// Most downloads the shelf lists at once. Older ones stay in the model.
pub const SHOWN: usize = 3;
/// Height of the shelf's "Downloads" header.
pub const SHELF_HEADER: f64 = 24.0;
/// Height of one download row: a name and a status line.
pub const SHELF_ROW: f64 = 40.0;
/// Size of the cancel, show in Finder and remove buttons.
pub const SHELF_ACTION: f64 = 20.0;
/// Width of the "Clear" button in the header.
pub const SHELF_CLEAR: f64 = 40.0;

/// The engine's ID for a download. Unique while the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DownloadId(pub u32);

/// Where a download stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStatus {
    /// Bytes are still arriving.
    InProgress,
    /// The file is on disk.
    Done,
    /// Someone cancelled it.
    Cancelled,
    /// The network or disk failed.
    Failed,
}

impl DownloadStatus {
    /// True once the download will not change again.
    #[must_use]
    pub fn is_finished(self) -> bool {
        self != Self::InProgress
    }
}

/// One report from the engine about a download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadUpdate {
    /// Which download.
    pub id: DownloadId,
    /// Where the file is saved.
    pub path: PathBuf,
    /// Bytes received so far.
    pub received: u64,
    /// Full size in bytes, if known.
    pub total: Option<u64>,
    /// Where it stands.
    pub status: DownloadStatus,
}

/// One download in the shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// The engine's ID.
    pub id: DownloadId,
    /// Where the file is saved.
    pub path: PathBuf,
    /// Bytes received so far.
    pub received: u64,
    /// Full size in bytes, if known.
    pub total: Option<u64>,
    /// Where it stands.
    pub status: DownloadStatus,
    /// The agent that started it. `None` when you did.
    pub agent: Option<String>,
}

impl Download {
    /// The file name, as shown in the row.
    #[must_use]
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    /// Share received, from 0 to 1. `None` when the size is unknown.
    #[must_use]
    pub fn fraction(&self) -> Option<f64> {
        let total = self.total.filter(|t| *t > 0)?;
        // Byte counts far below 2^52, so the casts are exact enough for a bar.
        #[allow(clippy::cast_precision_loss)]
        Some((self.received as f64 / total as f64).clamp(0.0, 1.0))
    }

    /// The line under the name: progress, size or outcome. Starts with the agent's
    /// name for an agent's download, since the agent said it.
    #[must_use]
    pub fn status_line(&self) -> String {
        let status = match self.status {
            DownloadStatus::InProgress if self.received == 0 => "Starting".to_owned(),
            DownloadStatus::InProgress => match self.total {
                Some(total) => progress_text(self.received, total),
                None => format_bytes(self.received),
            },
            DownloadStatus::Done => format_bytes(self.total.unwrap_or(self.received)),
            DownloadStatus::Cancelled => "Cancelled".to_owned(),
            DownloadStatus::Failed => "Couldn't download".to_owned(),
        };
        match &self.agent {
            Some(agent) => format!("{agent} \u{b7} {status}"),
            None => status,
        }
    }

    /// The row's button, if it has one: cancel while running, show in Finder when
    /// done, remove when it failed or was cancelled.
    #[must_use]
    pub fn action(&self) -> RowAction {
        match self.status {
            DownloadStatus::InProgress => RowAction::Cancel,
            DownloadStatus::Done => RowAction::ShowInFinder,
            DownloadStatus::Cancelled | DownloadStatus::Failed => RowAction::Remove,
        }
    }
}

/// The button at the right of a download row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Stop the download.
    Cancel,
    /// Reveal the file in Finder.
    ShowInFinder,
    /// Take the row off the shelf.
    Remove,
}

impl RowAction {
    /// The SF Symbol drawn for it.
    #[must_use]
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Cancel | Self::Remove => "xmark",
            Self::ShowInFinder => "magnifyingglass",
        }
    }

    /// What VoiceOver and the tooltip say.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Cancel => "Cancel download",
            Self::ShowInFinder => "Show in Finder",
            Self::Remove => "Remove from list",
        }
    }
}

/// What a model change means for the views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing visible changed.
    None,
    /// Only bytes moved. Rows stay where they are.
    Progress,
    /// A row came, went or changed state. Lay the shelf out again.
    List,
}

/// Every download this session, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Downloads {
    items: Vec<Download>,
}

impl Downloads {
    /// Applies an engine report. A new ID adds a row, credited to `agent`.
    /// Reports after a download finished are ignored.
    pub fn apply(&mut self, update: DownloadUpdate, agent: Option<&str>) -> Change {
        let Some(item) = self.items.iter_mut().find(|d| d.id == update.id) else {
            self.items.insert(
                0,
                Download {
                    id: update.id,
                    path: update.path,
                    received: update.received,
                    total: update.total,
                    status: update.status,
                    agent: agent.map(str::to_owned),
                },
            );
            return Change::List;
        };
        if item.status.is_finished() {
            return Change::None;
        }
        let change = if item.status != update.status || item.path != update.path {
            Change::List
        } else if item.received != update.received || item.total != update.total {
            Change::Progress
        } else {
            Change::None
        };
        item.path = update.path;
        item.received = update.received;
        item.total = update.total.or(item.total);
        item.status = update.status;
        change
    }

    /// A download by ID.
    #[must_use]
    pub fn get(&self, id: DownloadId) -> Option<&Download> {
        self.items.iter().find(|d| d.id == id)
    }

    /// Every download, newest first.
    #[must_use]
    pub fn all(&self) -> &[Download] {
        &self.items
    }

    /// The downloads the shelf lists: the newest [`SHOWN`].
    #[must_use]
    pub fn shown(&self) -> &[Download] {
        &self.items[..self.items.len().min(SHOWN)]
    }

    /// True when there is nothing to list.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Downloads still running.
    #[must_use]
    pub fn in_progress(&self) -> usize {
        self.items
            .iter()
            .filter(|d| !d.status.is_finished())
            .count()
    }

    /// True when "Clear" has something to clear.
    #[must_use]
    pub fn has_finished(&self) -> bool {
        self.items.iter().any(|d| d.status.is_finished())
    }

    /// Removes every finished download from the list. Files stay on disk.
    /// Returns true if any were removed.
    pub fn clear_finished(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|d| !d.status.is_finished());
        self.items.len() != before
    }

    /// Removes one finished download from the list. Running ones stay.
    /// Returns true if it was removed.
    pub fn remove(&mut self, id: DownloadId) -> bool {
        let before = self.items.len();
        self.items.retain(|d| d.id != id || !d.status.is_finished());
        self.items.len() != before
    }

    /// The path of a finished file, for open and show in Finder.
    #[must_use]
    pub fn done_path(&self, id: DownloadId) -> Option<&Path> {
        self.get(id)
            .filter(|d| d.status == DownloadStatus::Done)
            .map(|d| d.path.as_path())
    }
}

/// The agent to credit for a download a tab started: its owner, but only while the
/// agent drives it. Once you take over or are asked to help, the download is yours.
#[must_use]
pub fn agent_for(tab: Option<&Tab>) -> Option<&str> {
    let agent = tab?.agent.as_ref()?;
    (agent.control == Control::Agent).then_some(agent.name.as_str())
}

/// A byte count in decimal units, as Finder shows it: `840 bytes`, `1.2 MB`.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    match unit_for(bytes) {
        None => format!("{bytes} bytes"),
        Some((div, unit)) => format!("{} {unit}", scaled(bytes, div)),
    }
}

/// `4.2 of 12 MB`, or `640 KB of 1.2 GB` when the units differ.
fn progress_text(received: u64, total: u64) -> String {
    let unit = unit_for(total);
    if unit_for(received) == unit
        && let Some((div, name)) = unit
    {
        return format!("{} of {} {name}", scaled(received, div), scaled(total, div));
    }
    format!("{} of {}", format_bytes(received), format_bytes(total))
}

/// The divisor and unit name for a size, or `None` below a kilobyte.
fn unit_for(bytes: u64) -> Option<(u64, &'static str)> {
    [
        (1_000_000_000_000, "TB"),
        (1_000_000_000, "GB"),
        (1_000_000, "MB"),
        (1_000, "KB"),
    ]
    .into_iter()
    .find(|(div, _)| bytes >= *div)
}

/// `bytes / div` with one decimal under 10 and none above, as Finder does.
fn scaled(bytes: u64, div: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let value = bytes as f64 / div as f64;
    if value < 10.0 {
        let text = format!("{value:.1}");
        text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
    } else {
        format!("{value:.0}")
    }
}

/// What the pointer is over in the shelf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShelfHit {
    /// The "Clear" button in the header.
    Clear,
    /// A row's body. Opens a finished file.
    Row(DownloadId),
    /// A row's button.
    Action(DownloadId, RowAction),
}

/// Where the shelf and its parts go.
#[derive(Debug, Clone, PartialEq)]
pub struct ShelfLayout {
    /// The shelf in sidebar coordinates. Zero height when it is hidden.
    pub frame: Rect,
    /// The header label, in shelf coordinates.
    pub header: Rect,
    /// The "Clear" button, in shelf coordinates. `None` when nothing is finished.
    pub clear: Option<Rect>,
    /// Each shown row, in shelf coordinates, with its button.
    pub rows: Vec<(DownloadId, Rect, Rect, RowAction)>,
}

impl ShelfLayout {
    /// Space the shelf takes from the bottom of the tab list.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.frame.height
    }

    /// What is at `(x, y)` in shelf coordinates.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<ShelfHit> {
        if self.clear.is_some_and(|r| r.contains(x, y)) {
            return Some(ShelfHit::Clear);
        }
        self.rows
            .iter()
            .find(|(_, row, ..)| row.contains(x, y))
            .map(|(id, _, button, action)| {
                if button.contains(x, y) {
                    ShelfHit::Action(*id, *action)
                } else {
                    ShelfHit::Row(*id)
                }
            })
    }
}

/// Lays out the shelf at the bottom of a sidebar `width` by `height`, just above
/// the space dots. Empty when there are no downloads.
#[must_use]
pub fn shelf_layout(downloads: &Downloads, width: f64, height: f64) -> ShelfLayout {
    let shown = downloads.shown();
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let bottom = (height - BOTTOM_BAR_HEIGHT).max(0.0);
    if shown.is_empty() {
        return ShelfLayout {
            frame: Rect::new(SIDEBAR_PAD, bottom, inner, 0.0),
            header: Rect::new(0.0, 0.0, inner, 0.0),
            clear: None,
            rows: Vec::new(),
        };
    }
    #[allow(clippy::cast_precision_loss)]
    let n = shown.len() as f64;
    let rows_height = n * SHELF_ROW + (n - 1.0) * ROW_GAP;
    let total = (SHELF_HEADER + rows_height + space::S4).min(bottom);
    let header = Rect::new(space::S8, 0.0, inner - space::S8, SHELF_HEADER);
    let clear = downloads.has_finished().then(|| {
        Rect::new(
            inner - SHELF_CLEAR - space::S4,
            0.0,
            SHELF_CLEAR,
            SHELF_HEADER,
        )
    });
    let rows = shown
        .iter()
        .enumerate()
        .map(|(i, d)| {
            #[allow(clippy::cast_precision_loss)]
            let y = SHELF_HEADER + i as f64 * (SHELF_ROW + ROW_GAP);
            let row = Rect::new(0.0, y, inner, SHELF_ROW);
            let button = Rect::new(
                inner - SHELF_ACTION - space::S8,
                y + (SHELF_ROW - SHELF_ACTION) / 2.0,
                SHELF_ACTION,
                SHELF_ACTION,
            );
            (d.id, row, button, d.action())
        })
        .collect();
    ShelfLayout {
        frame: Rect::new(SIDEBAR_PAD, bottom - total, inner, total),
        header,
        clear,
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::browser::{AgentTab, NavState};
    use tandem_core::TabId;

    fn update(
        id: u32,
        received: u64,
        total: Option<u64>,
        status: DownloadStatus,
    ) -> DownloadUpdate {
        DownloadUpdate {
            id: DownloadId(id),
            path: PathBuf::from(format!("/Users/me/Downloads/file{id}.zip")),
            received,
            total,
            status,
        }
    }

    fn tab(agent: Option<(&str, Control)>) -> Tab {
        Tab {
            id: TabId::new(),
            url: "https://a.test/".to_owned(),
            title: String::new(),
            nav: NavState::default(),
            agent: agent.map(|(name, control)| AgentTab {
                name: name.to_owned(),
                control,
                taken: false,
            }),
            favicon: None,
            audio: Default::default(),
            pinned_url: None,
        }
    }

    #[test]
    fn new_downloads_go_first_and_keep_their_agent() {
        let mut d = Downloads::default();
        assert_eq!(
            d.apply(update(1, 0, None, DownloadStatus::InProgress), None),
            Change::List
        );
        assert_eq!(
            d.apply(
                update(2, 0, None, DownloadStatus::InProgress),
                Some("Claude")
            ),
            Change::List
        );
        assert_eq!(d.all()[0].id, DownloadId(2));
        assert_eq!(d.all()[0].agent.as_deref(), Some("Claude"));
        // Later reports do not change who started it.
        d.apply(update(2, 10, Some(100), DownloadStatus::InProgress), None);
        assert_eq!(d.all()[0].agent.as_deref(), Some("Claude"));
        assert_eq!(d.in_progress(), 2);
    }

    #[test]
    fn progress_and_state_changes() {
        let mut d = Downloads::default();
        d.apply(update(1, 0, Some(200), DownloadStatus::InProgress), None);
        assert_eq!(
            d.apply(update(1, 50, Some(200), DownloadStatus::InProgress), None),
            Change::Progress
        );
        assert_eq!(
            d.get(DownloadId(1)).and_then(Download::fraction),
            Some(0.25)
        );
        assert_eq!(
            d.apply(update(1, 50, Some(200), DownloadStatus::InProgress), None),
            Change::None
        );
        assert_eq!(
            d.apply(update(1, 200, Some(200), DownloadStatus::Done), None),
            Change::List
        );
        // Finished is final.
        assert_eq!(
            d.apply(update(1, 0, None, DownloadStatus::InProgress), None),
            Change::None
        );
        assert_eq!(
            d.get(DownloadId(1)).map(|x| x.status),
            Some(DownloadStatus::Done)
        );
    }

    #[test]
    fn unknown_size_has_no_fraction() {
        let mut d = Downloads::default();
        d.apply(update(1, 10, None, DownloadStatus::InProgress), None);
        assert_eq!(d.get(DownloadId(1)).and_then(Download::fraction), None);
    }

    #[test]
    fn shelf_shows_the_newest_three() {
        let mut d = Downloads::default();
        for id in 1..=5 {
            d.apply(update(id, 0, None, DownloadStatus::InProgress), None);
        }
        let ids: Vec<u32> = d.shown().iter().map(|x| x.id.0).collect();
        assert_eq!(ids, [5, 4, 3]);
    }

    #[test]
    fn clear_and_remove_only_touch_finished_downloads() {
        let mut d = Downloads::default();
        d.apply(update(1, 0, None, DownloadStatus::InProgress), None);
        d.apply(update(2, 9, Some(9), DownloadStatus::Done), None);
        d.apply(update(3, 0, None, DownloadStatus::Cancelled), None);
        assert!(!d.remove(DownloadId(1)));
        assert!(d.remove(DownloadId(3)));
        assert!(d.has_finished());
        assert!(d.clear_finished());
        assert_eq!(d.all().len(), 1);
        assert!(!d.has_finished());
        assert!(!d.clear_finished());
    }

    #[test]
    fn done_path_only_for_finished_files() {
        let mut d = Downloads::default();
        d.apply(update(1, 0, None, DownloadStatus::InProgress), None);
        assert_eq!(d.done_path(DownloadId(1)), None);
        d.apply(update(1, 5, Some(5), DownloadStatus::Done), None);
        assert_eq!(
            d.done_path(DownloadId(1)),
            Some(Path::new("/Users/me/Downloads/file1.zip"))
        );
    }

    #[test]
    fn status_lines() {
        let mut d = Downloads::default();
        d.apply(
            update(1, 0, Some(12_000_000), DownloadStatus::InProgress),
            None,
        );
        let line = |d: &Downloads| {
            d.get(DownloadId(1))
                .map(Download::status_line)
                .unwrap_or_default()
        };
        assert_eq!(line(&d), "Starting");
        d.apply(
            update(1, 4_200_000, Some(12_000_000), DownloadStatus::InProgress),
            None,
        );
        assert_eq!(line(&d), "4.2 of 12 MB");
        d.apply(
            update(1, 640_000, Some(1_200_000_000), DownloadStatus::InProgress),
            None,
        );
        assert_eq!(line(&d), "640 KB of 1.2 GB");
        d.apply(update(1, 0, None, DownloadStatus::Failed), None);
        assert_eq!(line(&d), "Couldn't download");

        let mut agent = Downloads::default();
        agent.apply(
            update(1, 3_000, None, DownloadStatus::InProgress),
            Some("Claude"),
        );
        assert_eq!(line(&agent), "Claude \u{b7} 3 KB");
        agent.apply(update(1, 0, None, DownloadStatus::Cancelled), None);
        assert_eq!(line(&agent), "Claude \u{b7} Cancelled");
    }

    #[test]
    fn byte_formatting() {
        assert_eq!(format_bytes(0), "0 bytes");
        assert_eq!(format_bytes(999), "999 bytes");
        assert_eq!(format_bytes(1_000), "1 KB");
        assert_eq!(format_bytes(1_250), "1.2 KB");
        assert_eq!(format_bytes(15_600_000), "16 MB");
        assert_eq!(format_bytes(2_000_000_000_000), "2 TB");
    }

    #[test]
    fn credit_goes_to_the_agent_only_while_it_drives() {
        assert_eq!(agent_for(None), None);
        assert_eq!(agent_for(Some(&tab(None))), None);
        assert_eq!(
            agent_for(Some(&tab(Some(("Claude", Control::Agent))))),
            Some("Claude")
        );
        assert_eq!(
            agent_for(Some(&tab(Some(("Claude", Control::Human))))),
            None
        );
        let waiting = Control::AwaitingHuman {
            reason: "2FA".to_owned(),
        };
        assert_eq!(agent_for(Some(&tab(Some(("Claude", waiting))))), None);
    }

    #[test]
    fn row_actions() {
        let mut d = Downloads::default();
        d.apply(update(1, 0, None, DownloadStatus::InProgress), None);
        d.apply(update(2, 1, Some(1), DownloadStatus::Done), None);
        d.apply(update(3, 0, None, DownloadStatus::Failed), None);
        let actions: Vec<RowAction> = d.all().iter().map(Download::action).collect();
        assert_eq!(
            actions,
            [
                RowAction::Remove,
                RowAction::ShowInFinder,
                RowAction::Cancel
            ]
        );
    }

    #[test]
    fn empty_shelf_takes_no_room() {
        let layout = shelf_layout(&Downloads::default(), 260.0, 800.0);
        assert_eq!(layout.height(), 0.0);
        assert_eq!(layout.hit(10.0, 10.0), None);
    }

    #[test]
    fn shelf_sits_above_the_space_dots() {
        let mut d = Downloads::default();
        d.apply(update(1, 0, None, DownloadStatus::InProgress), None);
        d.apply(update(2, 1, Some(1), DownloadStatus::Done), None);
        let layout = shelf_layout(&d, 260.0, 800.0);
        assert!((layout.frame.max_y() - (800.0 - BOTTOM_BAR_HEIGHT)).abs() < f64::EPSILON);
        assert_eq!(layout.frame.width, 260.0 - 2.0 * SIDEBAR_PAD);
        assert_eq!(layout.rows.len(), 2);
        assert!(layout.clear.is_some());
        let (id, row, button, action) = layout.rows[0];
        assert_eq!((id, action), (DownloadId(2), RowAction::ShowInFinder));
        assert_eq!(
            layout.hit(row.x + 4.0, row.y + 4.0),
            Some(ShelfHit::Row(DownloadId(2)))
        );
        let (bx, by) = button.center();
        assert_eq!(
            layout.hit(bx, by),
            Some(ShelfHit::Action(DownloadId(2), RowAction::ShowInFinder))
        );
        let clear = layout.clear.map(|r| r.center()).unwrap_or_default();
        assert_eq!(layout.hit(clear.0, clear.1), Some(ShelfHit::Clear));
    }

    #[test]
    fn no_clear_while_everything_runs() {
        let mut d = Downloads::default();
        d.apply(update(1, 0, None, DownloadStatus::InProgress), None);
        assert!(shelf_layout(&d, 260.0, 800.0).clear.is_none());
    }

    #[test]
    fn shelf_never_grows_past_the_sidebar() {
        let mut d = Downloads::default();
        for id in 1..=3 {
            d.apply(update(id, 0, None, DownloadStatus::InProgress), None);
        }
        let layout = shelf_layout(&d, 260.0, 100.0);
        assert!(layout.frame.y >= 0.0);
    }
}
