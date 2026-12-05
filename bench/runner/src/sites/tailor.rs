//! Tailors for a run: files in the shape a tailor's body takes, proposed and approved
//! in the fresh profile before the app starts, so they apply on every page they match.
//! A run with tailors on checks the tailor layer does not break a site.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tandem_tailors::{Body, MadeBy, TailorStore};

use crate::error::AgentbenchError;

/// Proposes and approves each tailor in `files` in `profile`.
pub fn seed(profile: &Path, files: &[PathBuf]) -> Result<(), AgentbenchError> {
    if files.is_empty() {
        return Ok(());
    }
    let store = TailorStore::open(profile);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    for file in files {
        let text = std::fs::read_to_string(file).map_err(|source| AgentbenchError::Io {
            path: file.clone(),
            source,
        })?;
        let fail = |e: String| AgentbenchError::Runner(format!("{}: {e}", file.display()));
        let body: Body = serde_json::from_str(&text).map_err(|e| fail(e.to_string()))?;
        let tailor = store
            .propose(None, body, MadeBy::You, now)
            .map_err(|e| fail(e.to_string()))?;
        store.approve(&tailor.id).map_err(|e| fail(e.to_string()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kept_tailor_is_approved_and_applies() {
        let dir = std::env::temp_dir().join(format!("sites-tailor-{}", std::process::id()));
        let file = crate::bench_dir().join("sites/tailors/feature-pages.json");
        seed(&dir, &[file]).unwrap();
        let set = TailorStore::open(&dir).active_set();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(set.tailors.len(), 1);
        assert_eq!(
            set.matching("http://127.0.0.1:8740/r/abc/features/webgl.html")
                .len(),
            1
        );
        assert_eq!(
            set.matching("http://localhost:8740/r/abc/features/popup-child.html")
                .len(),
            1
        );
    }
}
