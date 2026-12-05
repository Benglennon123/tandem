//! Auto-archive: human tabs unused too long are closed.
//!
//! [`crate::model::archive`] picks the tabs. This closes them as one batch, so a
//! single "Reopen closed tab" brings them all back, and saves the session. They
//! show in the recently closed list marked "archived", not in a list of their own.

use std::time::Duration;

use super::*;

impl State {
    /// Sets how long a tab may go unused before it is archived. `None` turns
    /// archiving off.
    pub(crate) fn set_archive_after(&mut self, after: Option<Duration>) {
        tracing::info!(?after, "auto-archive");
        self.stale.set_after(after);
        self.archive_stale_tabs();
    }

    /// Archives every tab unused past the set time.
    pub(crate) fn archive_stale_tabs(&mut self) {
        let idle = &self.idle;
        let due = self
            .stale
            .due(&self.browser, |id| idle.is_downloading(id), Instant::now());
        if due.is_empty() {
            return;
        }
        tracing::info!(count = due.len(), "stale tabs archived");
        crate::mac::usage::feature_via(
            tandem_telemetry::Feature::AutoArchive,
            tandem_telemetry::Via::Auto,
        );
        self.close_many(&due);
        self.note_archived(&due);
        self.render(ROWS_DURATION);
        self.save_session();
    }
}
