//! Forgetting closed tabs kept past the time Settings > Tabs sets. Times are by
//! the wall clock, so a tab closed before a relaunch keeps its age.
//!
//! With "Until you quit", closed tabs stay out of the session file, so quitting
//! clears them. Until the settings arrive the controller keeps them on disk, so
//! an early save at launch never drops what the last run kept.

use std::time::{Duration, SystemTime};

use super::super::{ROWS_DURATION, State};

/// How long closed tabs are kept, as the controller knows it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Keep {
    /// The settings have not said yet.
    #[default]
    Unknown,
    /// Forget each tab this long after it closed.
    For(Duration),
    /// Keep them until tandem quits, and never on disk.
    UntilQuit,
}

impl State {
    /// Sets how long closed tabs are kept, and forgets any kept too long. `None`
    /// keeps them until tandem quits.
    pub(crate) fn set_keep_closed(&mut self, keep: Option<Duration>) {
        tracing::info!(?keep, "keep closed tabs");
        self.closed
            .keep
            .set(keep.map_or(Keep::UntilQuit, Keep::For));
        self.forget_old_closed();
    }

    /// True when closed tabs go in the session file.
    pub(in super::super) fn saves_closed(&self) -> bool {
        self.closed.keep.get() != Keep::UntilQuit
    }

    /// Forgets closed tabs kept past their time.
    pub(crate) fn forget_old_closed(&mut self) {
        let Keep::For(keep) = self.closed.keep.get() else {
            return;
        };
        let Some(cutoff) = SystemTime::now().checked_sub(keep) else {
            return;
        };
        let gone = self.browser.forget_closed_before(cutoff);
        if gone > 0 {
            tracing::info!(count = gone, "old closed tabs forgotten");
            self.render(ROWS_DURATION);
        }
    }
}
