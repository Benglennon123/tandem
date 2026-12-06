//! The recording: every response the sites sent, kept on disk and found again
//! by address. Pure apart from reading and writing the files.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

/// One recorded response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// The full address it answered.
    pub(crate) url: String,
    /// Its status.
    pub(crate) status: u16,
    /// The headers worth replaying, see [`keep_header`].
    pub(crate) headers: Vec<(String, String)>,
    /// Its body's file under `bodies/`, if it had one.
    pub(crate) body: Option<String>,
}

/// Headers replayed as recorded. The rest describe the connection or the
/// encoding, which the replay sets itself. `date` and `age` are dropped, so a
/// response counts as fresh from when it is replayed.
pub(crate) fn keep_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "content-type"
            | "cache-control"
            | "expires"
            | "last-modified"
            | "etag"
            | "location"
            | "vary"
            | "set-cookie"
            | "access-control-allow-origin"
            | "access-control-allow-credentials"
            | "access-control-allow-headers"
            | "access-control-allow-methods"
            | "timing-allow-origin"
            | "content-security-policy"
            | "cross-origin-opener-policy"
            | "cross-origin-embedder-policy"
            | "cross-origin-resource-policy"
            | "link"
            | "x-frame-options"
    )
}

/// The address without its query or fragment.
fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// The recording, ready to answer requests.
#[derive(Debug, Default)]
pub(crate) struct Archive {
    entries: Vec<Entry>,
    exact: HashMap<String, usize>,
    by_path: HashMap<String, usize>,
}

impl Archive {
    /// An archive of `entries`. A later entry for the same address wins.
    pub(crate) fn new(entries: Vec<Entry>) -> Archive {
        let mut archive = Archive::default();
        for entry in entries {
            archive.add(entry);
        }
        archive
    }

    /// Adds `entry`, replacing one for the same address.
    pub(crate) fn add(&mut self, entry: Entry) {
        let at = self.entries.len();
        self.exact.insert(entry.url.clone(), at);
        self.by_path
            .entry(without_query(&entry.url).to_owned())
            .or_insert(at);
        self.entries.push(entry);
    }

    /// The response for `url`: recorded for that address, or else for the same
    /// address with another query, as cache-busting queries change each load.
    pub(crate) fn find(&self, url: &str) -> Option<&Entry> {
        let at = self
            .exact
            .get(url)
            .or_else(|| self.by_path.get(without_query(url)))?;
        self.entries.get(*at)
    }

    /// How many responses it holds.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Reads the archive in `dir`.
    pub(crate) fn read(dir: &Path) -> anyhow::Result<Archive> {
        let path = dir.join("index.json");
        let text = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "reading {}. Record the sites first with `just instant-bench --record`",
                path.display()
            )
        })?;
        Ok(Archive::new(serde_json::from_str(&text)?))
    }

    /// Writes the index to `dir`. Bodies are written as they are recorded.
    pub(crate) fn write(&self, dir: &Path) -> anyhow::Result<()> {
        // Only the entry each address resolves to.
        let kept: Vec<&Entry> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| self.exact.get(&e.url) == Some(i))
            .map(|(_, e)| e)
            .collect();
        std::fs::write(dir.join("index.json"), serde_json::to_string(&kept)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, status: u16) -> Entry {
        Entry {
            url: url.into(),
            status,
            headers: Vec::new(),
            body: None,
        }
    }

    #[test]
    fn exact_addresses_win_then_the_same_path() {
        let archive = Archive::new(vec![
            entry("https://a.org/x.js?v=1", 200),
            entry("https://a.org/x.js?v=2", 201),
            entry("https://a.org/", 202),
        ]);
        assert_eq!(
            archive.find("https://a.org/x.js?v=2").map(|e| e.status),
            Some(201)
        );
        assert_eq!(
            archive.find("https://a.org/x.js?t=99").map(|e| e.status),
            Some(200)
        );
        assert_eq!(
            archive.find("https://a.org/#top").map(|e| e.status),
            Some(202)
        );
        assert!(archive.find("https://b.org/").is_none());
    }

    #[test]
    fn a_later_recording_replaces_an_earlier_one() -> anyhow::Result<()> {
        let archive = Archive::new(vec![
            entry("https://a.org/", 200),
            entry("https://a.org/", 301),
        ]);
        assert_eq!(archive.find("https://a.org/").map(|e| e.status), Some(301));
        let dir = tempfile::tempdir()?;
        archive.write(dir.path())?;
        assert_eq!(Archive::read(dir.path())?.len(), 1);
        Ok(())
    }

    #[test]
    fn connection_headers_are_not_replayed() {
        assert!(keep_header("Cache-Control"));
        assert!(keep_header("location"));
        assert!(!keep_header("content-encoding"));
        assert!(!keep_header("content-length"));
        assert!(!keep_header("date"));
        assert!(!keep_header("strict-transport-security"));
    }
}
