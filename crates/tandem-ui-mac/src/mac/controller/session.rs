//! Session saving for the controller: hands the model to the session store
//! after each render, so every change the human sees is saved.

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
    pub(super) fn save_session(&mut self) {
        if let Some(store) = &mut self.session {
            store.update(SavedSession::capture(&self.browser, &self.sidebar));
        }
    }

    /// Writes any pending session change now.
    pub(crate) fn flush_session(&self) {
        if let Some(store) = &self.session {
            store.flush();
        }
    }
}
