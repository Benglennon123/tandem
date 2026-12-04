//! Session saving for the controller: hands the model to the session store
//! after each render, so every change the human sees is saved.
//!
//! Building the browser from the file is the model's job, see
//! `SavedSession::restore`. This file only wires the store to the window.

use super::State;
use crate::model::{SavedSession, Sidebar};
use crate::store::SessionStore;

impl State {
    /// Starts saving the session to `store`, and applies the restored sidebar.
    pub(crate) fn attach_session(&mut self, store: SessionStore, sidebar: Sidebar) {
        self.sidebar = sidebar;
        self.session = Some(store);
        self.render(0.0);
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

    /// Writes any pending session change now.
    pub(crate) fn flush_session(&self) {
        if let Some(store) = &self.session {
            store.flush();
        }
    }
}
