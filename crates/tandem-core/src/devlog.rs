//! A tab's console messages and network requests, as an agent reads them through
//! `tandem.logs`. The engine keeps them from the first time an agent drives the tab.
//! See ADR 0058.
//!
//! What comes back is short lines, not objects, since every byte lands in the agent's
//! context. By default only what went wrong: console errors and failed requests.

use serde::{Deserialize, Serialize};

/// The most lines of each kind a read returns when the agent sets no limit.
pub const DEFAULT_LIMIT: u32 = 20;

/// The most lines of each kind a read may ask for.
pub const MAX_LIMIT: u32 = 200;

/// Where a read starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Since {
    /// The main frame's last document load.
    #[default]
    Load,
    /// The tab's previous read, so a check after each step sees only what is new.
    Last,
}

/// What to read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevLogQuery {
    /// Every console message and every request, not only errors and failures.
    #[serde(default)]
    pub all: bool,
    /// Where to start.
    #[serde(default)]
    pub since: Since,
    /// Keeps lines whose text or URL holds this, in any case.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub matching: Option<String>,
    /// The most lines of each kind, [`DEFAULT_LIMIT`] by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

impl DevLogQuery {
    /// The most lines of each kind this read returns, within [`MAX_LIMIT`].
    #[must_use]
    pub fn limit(&self) -> usize {
        let limit = self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        usize::try_from(limit).unwrap_or(usize::MAX)
    }
}

/// What a read found, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevLog {
    /// Console lines, such as `error: Uncaught TypeError: x is undefined (app.js:12)`.
    pub console: Vec<String>,
    /// Request lines, such as `404 GET /api/user (fetch, 12 ms)`.
    pub network: Vec<String>,
    /// What was left out or is still loading, when anything was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_reads_from_a_script_object() {
        let query: DevLogQuery =
            serde_json::from_value(serde_json::json!({ "since": "last", "match": "api" })).unwrap();
        assert_eq!(query.since, Since::Last);
        assert_eq!(query.matching.as_deref(), Some("api"));
        assert!(!query.all);
        assert_eq!(query.limit(), 20);
        let query = DevLogQuery {
            limit: Some(5000),
            ..DevLogQuery::default()
        };
        assert_eq!(query.limit(), 200);
    }

    #[test]
    fn an_empty_log_leaves_out_its_note() {
        let json = serde_json::to_value(DevLog::default()).unwrap();
        assert_eq!(json, serde_json::json!({ "console": [], "network": [] }));
    }
}
