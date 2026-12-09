//! Session saving for the controller: hands the model to the session store
//! after each render, so every change the human sees is saved.
//!
//! Building the browser from the file is the model's job, see
//! `SavedSession::restore`. This file only wires the store to the window.

use super::State;
use crate::model::{SavedSession, Sidebar};
use crate::store::WindowSession;

impl State {
    /// Starts saving the window to `store`, and applies the restored sidebar if
    /// there is one.
    pub(crate) fn attach_session(&mut self, store: WindowSession, sidebar: Option<Sidebar>) {
        if let Some(sidebar) = sidebar {
            self.sidebar = sidebar;
        }
        // Restored tabs have no page yet. Getting it is no load the human asked for.
        for tab in self.browser.tabs() {
            if !self.tab_views.contains(tab.id) {
                self.row_spinners.rested(tab.id);
            }
        }
        self.session = Some(store);
        self.render(0.0);
    }

    /// The window is closing. It saves nothing more, and leaves the session file
    /// unless the app is quitting or it is the last window. See `WindowSession::forget`.
    pub(super) fn detach_session(&mut self) {
        if let Some(store) = self.session.take() {
            store.forget();
        }
    }

    /// Queues a save if the session changed. The store debounces the write.
    /// A private window is never saved, even with a store attached.
    pub(super) fn save_session(&mut self) {
        let kind = self.kind();
        let closed = self.saves_closed();
        if let Some(store) = &mut self.session
            && let Some(saved) = SavedSession::capture_window(kind, &self.browser, &self.sidebar)
        {
            store.update(if closed {
                saved
            } else {
                saved.without_closed()
            });
        }
    }
}
