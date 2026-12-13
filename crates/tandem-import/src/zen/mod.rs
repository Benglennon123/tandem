//! Zen's sidebar: workspaces, pinned tabs, folders and Essentials, from one profile.
//!
//! Zen moved this data twice, so each store is tried, newest first:
//!
//! 1. `zen-sessions.jsonlz4`, then its `zen-sessions-backup/clean.jsonlz4` copy.
//! 2. Firefox's session store as older Zen versions extend it: the newer of
//!    `sessionstore.jsonlz4` and `sessionstore-backups/recovery.jsonlz4`, then
//!    `sessionstore-backups/previous.jsonlz4`.
//! 3. The `zen_workspaces` and `zen_pins` tables in `places.sqlite`.
//!
//! Each file is read whole into memory and never opened for writing, so a running
//! Zen is not a problem. The sidebar is extra: anything wrong with it is logged and
//! the profile's bookmarks and history still import.

mod layout;
mod mozlz4;
mod places;
mod session;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::Connection;

use crate::{Bookmark, ImportError, ImportedSidebar, Source};
use layout::Sidebar;

/// Reads the sidebar of the Zen profile in `profile`. `places` is an open copy of
/// its `places.sqlite`. Returns the sidebar and all of its pages as bookmarks.
pub(crate) fn read_sidebar(
    profile: &Path,
    places: &Connection,
) -> (ImportedSidebar, Vec<Bookmark>) {
    let mut sidebar = candidates(profile)
        .iter()
        .find_map(|path| read_session(path))
        .unwrap_or_else(|| places::sidebar(places));
    // Versions between the two stores kept pinned tabs in the session but
    // workspace names in Places.
    if sidebar.spaces.is_empty() {
        sidebar.spaces = places::spaces(places);
    }
    let bookmarks = sidebar.bookmarks();
    tracing::info!(
        spaces = sidebar.spaces.len(),
        pinned = bookmarks.len(),
        "read Zen sidebar"
    );
    (sidebar.split().0, bookmarks)
}

/// Session files to try, in order.
fn candidates(profile: &Path) -> Vec<PathBuf> {
    let backups = profile.join("sessionstore-backups");
    let mut legacy = [
        profile.join("sessionstore.jsonlz4"),
        backups.join("recovery.jsonlz4"),
    ];
    // Firefox writes `recovery` while running and `sessionstore` at quit.
    legacy.sort_by_key(|p| std::cmp::Reverse(modified(p)));
    let mut out = vec![
        profile.join("zen-sessions.jsonlz4"),
        profile.join("zen-sessions-backup").join("clean.jsonlz4"),
    ];
    out.extend(legacy);
    out.push(backups.join("previous.jsonlz4"));
    out.retain(|p| p.exists());
    out
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The sidebar in one session file, or `None` when it holds none or cannot be read.
fn read_session(path: &Path) -> Option<Sidebar> {
    match parse_file(path) {
        Ok(sidebar) if !sidebar.is_empty() => Some(sidebar),
        Ok(_) => None,
        Err(error) => {
            let file = path.file_name().map(|n| n.to_string_lossy().into_owned());
            tracing::warn!(file, %error, "Zen session file not read");
            None
        }
    }
}

fn parse_file(path: &Path) -> Result<Sidebar, ImportError> {
    let bytes = fs::read(path).map_err(|e| Source::Zen.io_error(path, e))?;
    let json = mozlz4::decode(path, &bytes)?;
    let root = serde_json::from_slice(&json).map_err(|e| ImportError::Session {
        path: path.to_owned(),
        reason: e.to_string(),
    })?;
    Ok(session::parse(&root))
}

#[cfg(test)]
pub(crate) use mozlz4::encode as encode_mozlz4;

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, json: &str) {
        if let Some(dir) = path.parent() {
            assert!(fs::create_dir_all(dir).is_ok());
        }
        assert!(fs::write(path, mozlz4::encode(json.as_bytes())).is_ok());
    }

    fn places() -> Connection {
        let conn = Connection::open_in_memory().unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "CREATE TABLE zen_workspaces (uuid TEXT, name TEXT, position INTEGER);
             INSERT INTO zen_workspaces VALUES ('w1', 'From places', 1);
             CREATE TABLE zen_pins (uuid TEXT, title TEXT, url TEXT, workspace_uuid TEXT,
               position INTEGER, is_essential INTEGER, is_group INTEGER);
             INSERT INTO zen_pins VALUES ('p1', 'Old', 'https://old.test/', 'w1', 1, 0, 0);",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        conn
    }

    const TAB: &str = r#"{ "pinned": true, "zenWorkspace": "w1",
        "entries": [ { "url": "https://new.test/", "title": "New" } ] }"#;

    #[test]
    fn zen_sessions_wins_over_older_stores() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        write(
            &dir.path().join("zen-sessions.jsonlz4"),
            &format!(r#"{{ "spaces": [ {{ "uuid": "w1", "name": "Work" }} ], "tabs": [{TAB}] }}"#),
        );
        write(
            &dir.path().join("sessionstore.jsonlz4"),
            r#"{ "windows": [ { "spaces": [ { "uuid": "w1", "name": "Legacy" } ] } ] }"#,
        );
        let (_, bookmarks) = read_sidebar(dir.path(), &places());
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].url, "https://new.test/");
        assert_eq!(bookmarks[0].folder, ["Work"]);
        let (sidebar, _) = read_sidebar(dir.path(), &places());
        assert_eq!(sidebar.spaces.len(), 1);
        assert_eq!(sidebar.spaces[0].name, "Work");
        assert_eq!(sidebar.spaces[0].pinned[0].url, "https://new.test/");
        assert!(sidebar.spaces[0].pinned[0].folder.is_empty());
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_next() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert!(fs::write(dir.path().join("zen-sessions.jsonlz4"), b"mozLz40\0junk").is_ok());
        write(
            &dir.path().join("sessionstore-backups/recovery.jsonlz4"),
            &format!(r#"{{ "windows": [ {{ "tabs": [{TAB}] }} ] }}"#),
        );
        let (_, bookmarks) = read_sidebar(dir.path(), &places());
        assert_eq!(bookmarks[0].url, "https://new.test/");
        assert_eq!(bookmarks[0].folder, ["From places"], "names from Places");
    }

    #[test]
    fn without_session_files_places_is_read() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (_, bookmarks) = read_sidebar(dir.path(), &places());
        assert_eq!(bookmarks[0].url, "https://old.test/");
        assert_eq!(bookmarks[0].folder, ["From places"]);
    }
}
