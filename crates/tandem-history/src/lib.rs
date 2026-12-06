//! Browsing history and pinned tabs, kept in one SQLite file in the profile.
//!
//! [`HistoryStore`] owns `<profile>/history.sqlite`. It records every committed top-level
//! navigation with its URL, title, time, and whether the human or an agent made it.
//! [`frecency`] ranks pages for the command bar.
//!
//! There is no bookmarks feature here. Pinned tabs fill that role, and session
//! restore saves them. See ADR 0009. Bookmarks imported from other browsers are kept
//! only as search results for the command bar. See [`Import`] and ADR 0015.
//!
//! The store is synchronous. [`HistoryWriter`] runs its writes on a thread of its own,
//! so a UI thread never waits on the disk.

pub mod agents;
mod error;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
pub mod frecency;
mod imported;
pub mod sequence;
mod store;
mod writer;

use std::time::SystemTime;

pub use agents::{AgentLine, AgentTask};
pub use error::HistoryError;
pub use imported::{Import, ImportedBookmark, ImportedPage, from_unix_secs};
pub use store::{HistoryStore, SCHEMA_VERSION};
pub use writer::HistoryWriter;

/// Who made a visit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Visitor {
    /// The human, in their own tab or one they took over.
    Human,
    /// An agent, by display name.
    Agent(String),
}

impl Visitor {
    /// True for an agent visit.
    #[must_use]
    pub fn is_agent(&self) -> bool {
        matches!(self, Self::Agent(_))
    }
}

/// One page in history, with its visits summed up.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    /// The page URL. Unique in history.
    pub url: String,
    /// The last title the page reported. Empty if it never did.
    pub title: String,
    /// Visits the human made.
    pub human_visits: u32,
    /// Visits agents made.
    pub agent_visits: u32,
    /// Time of the most recent visit.
    pub last_visit: SystemTime,
    /// Who made the most recent visit.
    pub last_visitor: Visitor,
}

impl HistoryEntry {
    /// All visits, by anyone.
    #[must_use]
    pub fn visit_count(&self) -> u32 {
        self.human_visits.saturating_add(self.agent_visits)
    }
}
