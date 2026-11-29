//! The uploads section: folders an agent's `upload_file` may read files from.
//!
//! The profile's agent downloads folder is always allowed and is not listed here.
//! The broker checks every path against these folders before a page sees it.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The uploads section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UploadSettings {
    /// More folders agents may upload from, besides the agent downloads folder.
    /// Files in their subfolders count too.
    pub folders: Vec<PathBuf>,
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    #[test]
    fn no_extra_upload_folders_by_default() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert!(s.uploads.folders.is_empty());
        let s: Settings = serde_json::from_str(r#"{"uploads":{"folders":["/a/b"]}}"#)?;
        assert_eq!(s.uploads.folders, [std::path::PathBuf::from("/a/b")]);
        Ok(())
    }
}
