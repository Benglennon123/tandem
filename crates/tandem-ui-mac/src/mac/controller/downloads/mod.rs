//! Downloads in the chrome: the downloads button in the sidebar's tool shelf,
//! between settings and agents, or at the toolbar row's end with the tabs on
//! top, and the card it opens with every download this session. The button's
//! ring fills while files arrive.
//!
//! Each row is the file's icon and name over a quiet line with its progress,
//! size or outcome, and the ring or how long ago at its right. Your downloads
//! stay in ink. An agent's has its line in mono, in the accent: the agent's
//! voice. On hover the row's button takes the slot: cancel, show in Finder or
//! remove. A click on a finished row opens the file.
//!
//! The model and geometry live in [`crate::model::downloads`]. This module draws
//! them, and its `impl State` block applies engine reports and pointer presses.

mod button;
mod card;
mod files;
mod list;
pub(super) mod ring;
mod row_views;

use std::cell::Cell;
use std::time::SystemTime;

use tandem_core::TabId;

use self::button::BarButton;
use self::files::{open_downloads_folder, open_file, show_in_finder};
use self::list::ListViews;
use super::*;
use crate::model::downloads::list::{DownloadsCard, DownloadsHit};
use crate::model::downloads::{
    Change, DownloadStatus, DownloadUpdate, Downloads, RowAction, agent_for, notice,
};

/// The downloads this session, the tool shelf's button and the card.
pub(super) struct DownloadsView {
    model: Downloads,
    card: DownloadsCard,
    list: ListViews,
    button: BarButton,
    /// The pointer is over the tool shelf's button.
    hovered: Cell<bool>,
}

impl DownloadsView {
    /// Answers a press on the shelf button.
    pub(super) fn press_button(&self) {
        self.button.press();
    }

    /// The list's view, for working out what a click lands on.
    pub(super) fn host(&self) -> &NSView {
        &self.list.root
    }

    /// Every download this session.
    pub(super) fn model(&self) -> &Downloads {
        &self.model
    }

    /// True while the card is open.
    pub(super) fn is_open(&self) -> bool {
        self.card.is_open()
    }

    /// Builds the button on `sidebar`'s tool shelf and the list in `card`.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        sidebar: &NSView,
        card: &NSView,
    ) -> Self {
        Self {
            model: Downloads::default(),
            card: DownloadsCard::default(),
            list: ListViews::new(mtm, controller, card),
            button: BarButton::new(mtm, sidebar),
            hovered: Cell::new(false),
        }
    }
}

impl State {
    /// A download moved on. Credits a new one to the agent driving `tab`, if any.
    pub(crate) fn download_changed(&mut self, tab: Option<TabId>, update: DownloadUpdate) {
        if let Some(tab) = tab {
            // A tab stays loaded while its download runs. See `model::unload`.
            let running = update.status == DownloadStatus::InProgress;
            self.idle.download(tab, update.id, running);
        }
        let tab = tab.and_then(|t| self.browser.tab(t));
        let agent = agent_for(tab).map(str::to_owned);
        let id = update.id;
        let was = self.downloads.model.get(id).map(|d| d.status);
        let change = self
            .downloads
            .model
            .apply(update, agent.as_deref(), SystemTime::now());
        // The card is closed most of the time, so say when one of yours starts
        // or ends.
        if let Some(message) = self.downloads.model.get(id).and_then(|d| notice(was, d)) {
            self.show_notice(&message);
        }
        match change {
            Change::None => {}
            Change::Progress => {
                self.sync_downloads();
                if self.on_top() {
                    self.update_download_ring();
                }
            }
            Change::List => self.render(ROWS_DURATION),
        }
    }

    /// Fills the button's ring, and creates, removes and fills the card's rows.
    /// Part of the render pass.
    pub(super) fn sync_downloads(&mut self) {
        let d = &mut self.downloads;
        // Along the top the button shows only while there are downloads.
        if self.sidebar.side().is_top() && d.model.is_empty() {
            d.card.close();
        }
        d.button.show_ring(d.model.ring());
        d.button.light(d.card.is_open() || d.hovered.get());
        d.list.sync(self.mtm, &d.model);
    }

    /// Opens or closes the card, as the downloads button and ⌥⌘L do. In compact
    /// mode the sidebar peeks out with it. Returns how long the change takes.
    pub(super) fn show_downloads(&mut self) -> f64 {
        self.downloads.card.toggle();
        let open = self.downloads.card.is_open();
        tracing::debug!(open, "downloads card");
        if open && !self.sidebar.is_visible() {
            self.sidebar.set_peeking(true);
            return PEEK_DURATION;
        }
        0.0
    }

    /// Frames the downloads button on the sidebar's tool shelf.
    pub(super) fn place_downloads_button(&self, rect: Option<Rect>) {
        self.downloads.button.place(rect);
        self.downloads
            .button
            .describe(self.downloads.model.in_progress());
    }

    /// Lights the downloads button under the pointer. It stays lit while its
    /// card is open.
    pub(super) fn downloads_hover(&self, kind: Pointer, on: bool) {
        let on = match kind {
            Pointer::Moved => on,
            Pointer::Exited => false,
            _ => return,
        };
        let d = &self.downloads;
        d.hovered.set(on);
        d.button.light(on || d.card.is_open());
    }

    /// A pointer event on the list.
    pub(super) fn downloads_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let d = &self.downloads;
        let layout = d.list.current(&d.model, d.card.scroll());
        let Some(hit) = d.list.pointer(kind, x, y, &layout) else {
            return true;
        };
        let model = &mut self.downloads.model;
        match hit {
            DownloadsHit::Folder => open_downloads_folder(),
            DownloadsHit::Clear => {
                if model.clear_finished() {
                    self.render(ROWS_DURATION);
                }
            }
            DownloadsHit::Row(id) => {
                if let Some(path) = model.done_path(id) {
                    open_file(path);
                }
            }
            DownloadsHit::Action(id, RowAction::Cancel) => self.content.cancel_download(id),
            DownloadsHit::Action(id, RowAction::ShowInFinder) => {
                if let Some(path) = model.done_path(id) {
                    show_in_finder(path);
                }
            }
            DownloadsHit::Action(id, RowAction::Remove) => {
                if model.remove(id) {
                    self.render(ROWS_DURATION);
                }
            }
        }
        true
    }

    /// Scrolls the list.
    pub(super) fn downloads_scroll(&mut self, dy: f64) -> bool {
        let d = &mut self.downloads;
        let max = d.list.current(&d.model, d.card.scroll()).max_scroll();
        if d.card.scroll_by(dy, max) {
            d.list
                .layout_inside(&d.model, d.list.size(), d.card.scroll());
        }
        true
    }
}
