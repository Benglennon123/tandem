//! Forgetting closed tabs kept past the time Settings > Tabs sets. The list
//! lives in memory, so quitting clears it whatever the setting says.

use std::time::{Duration, Instant};

use super::super::{ROWS_DURATION, State};

impl State {
    /// Sets how long closed tabs are kept, and forgets any kept too long.
    pub(crate) fn set_keep_closed(&mut self, keep: Option<Duration>) {
        tracing::info!(?keep, "keep closed tabs");
        self.closed.keep.set(keep);
        self.forget_old_closed();
    }

    /// Forgets closed tabs kept past their time.
    pub(crate) fn forget_old_closed(&mut self) {
        let Some(keep) = self.closed.keep.get() else {
            return;
        };
        let Some(cutoff) = Instant::now().checked_sub(keep) else {
            return;
        };
        let gone = self.browser.forget_closed_before(cutoff);
        if gone > 0 {
            tracing::info!(count = gone, "old closed tabs forgotten");
            self.render(ROWS_DURATION);
        }
    }
}
