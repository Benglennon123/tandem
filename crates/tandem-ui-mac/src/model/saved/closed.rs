//! Closed tabs in the session file, so the Closed list survives a relaunch.
//!
//! Each closed tab keeps its page, where it sat and who closed it, and when, as
//! seconds since 1970 by the wall clock. The controller leaves them out of the
//! file when Settings > Tabs keeps closed tabs only until you quit.

use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::SavedTab;
use crate::model::{ClosedBy, ClosedRecord, Section};

/// Which section a closed tab sat in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SavedSection {
    /// The window's Essentials.
    Essentials,
    /// The space's pinned tabs.
    Pinned,
    /// The space's tab list.
    Tabs,
}

/// Who closed a tab.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SavedClosedBy {
    /// The human.
    #[default]
    You,
    /// Auto-archive.
    Archive,
    /// An agent, by name.
    Agent(String),
}

/// One closed tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedClosed {
    /// Its page. Its `folder` is unused: the folder goes by name here.
    pub tab: SavedTab,
    /// Index of the space it closed in. `None` if that space was gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<usize>,
    /// The section it sat in.
    pub section: SavedSection,
    /// Its place in that section.
    #[serde(default)]
    pub index: usize,
    /// The name of the folder it sat in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Who closed it.
    #[serde(default, skip_serializing_if = "is_you")]
    pub by: SavedClosedBy,
    /// When it closed, in seconds since 1970.
    pub at: u64,
}

fn is_you(by: &SavedClosedBy) -> bool {
    *by == SavedClosedBy::You
}

impl SavedClosed {
    /// Saves one record.
    #[must_use]
    pub fn from_record(r: &ClosedRecord) -> Self {
        Self {
            tab: SavedTab {
                url: r.url.clone(),
                title: r.title.clone(),
                pinned_url: r.pinned_url.clone(),
                folder: None,
            },
            space: r.space,
            section: match r.section {
                Section::Essentials => SavedSection::Essentials,
                Section::Pinned => SavedSection::Pinned,
                Section::Tabs | Section::Agents => SavedSection::Tabs,
            },
            index: r.index,
            folder: r.folder.clone(),
            by: match &r.by {
                ClosedBy::You => SavedClosedBy::You,
                ClosedBy::Archive => SavedClosedBy::Archive,
                ClosedBy::Agent(name) => SavedClosedBy::Agent(name.clone()),
            },
            at: r.at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        }
    }

    /// The record to restore.
    #[must_use]
    pub fn to_record(&self) -> ClosedRecord {
        ClosedRecord {
            url: self.tab.url.clone(),
            title: self.tab.title.clone(),
            pinned_url: self.tab.pinned_url.clone(),
            space: self.space,
            section: match self.section {
                SavedSection::Essentials => Section::Essentials,
                SavedSection::Pinned => Section::Pinned,
                SavedSection::Tabs => Section::Tabs,
            },
            index: self.index,
            folder: self.folder.clone(),
            by: match &self.by {
                SavedClosedBy::You => ClosedBy::You,
                SavedClosedBy::Archive => ClosedBy::Archive,
                SavedClosedBy::Agent(name) => ClosedBy::Agent(name.clone()),
            },
            at: UNIX_EPOCH + Duration::from_secs(self.at),
        }
    }
}

/// Saves the closed stack, oldest batch first.
#[must_use]
pub fn save(batches: &[Vec<ClosedRecord>]) -> Vec<Vec<SavedClosed>> {
    batches
        .iter()
        .map(|b| b.iter().map(SavedClosed::from_record).collect())
        .collect()
}

/// The records to restore, oldest batch first. Drops empty batches.
#[must_use]
pub fn restore(batches: &[Vec<SavedClosed>]) -> Vec<Vec<ClosedRecord>> {
    batches
        .iter()
        .filter(|b| !b.is_empty())
        .map(|b| b.iter().map(SavedClosed::to_record).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_shape_is_short() {
        let saved = SavedClosed {
            tab: SavedTab {
                url: "https://a.test/".into(),
                title: "A".into(),
                pinned_url: None,
                folder: None,
            },
            space: Some(0),
            section: SavedSection::Tabs,
            index: 2,
            folder: None,
            by: SavedClosedBy::You,
            at: 1_800_000_000,
        };
        let json = serde_json::to_string(&saved).unwrap();
        assert_eq!(
            json,
            r#"{"tab":{"url":"https://a.test/","title":"A"},"space":0,"section":"tabs","index":2,"at":1800000000}"#
        );
        let agent = SavedClosed {
            by: SavedClosedBy::Agent("claude".into()),
            ..saved.clone()
        };
        let json = serde_json::to_string(&agent).unwrap();
        assert!(json.contains(r#""by":{"agent":"claude"}"#));
        let back: SavedClosed = serde_json::from_str(&json).unwrap();
        assert_eq!(back, agent);
        assert_eq!(SavedClosed::from_record(&back.to_record()), back);
    }
}
