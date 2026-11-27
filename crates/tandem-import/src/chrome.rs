//! Chromium browsers (Chrome, Arc, Brave): a `Bookmarks` JSON file and a `History`
//! SQLite database per profile.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::sqlite::{history_error, open_copy};
use crate::{Bookmark, HistoryEntry, ImportError, Imported, MAX_HISTORY, Source};

/// Seconds from 1601-01-01, Chrome's epoch, to the Unix epoch.
const EPOCH_OFFSET: i64 = 11_644_473_600;

/// Reads every Chromium profile under `dir` and merges them.
pub(crate) fn read(source: Source, dir: &Path, scratch: &Path) -> Result<Imported, ImportError> {
    let mut out = Imported::default();
    let profiles = profiles(source, dir)?;
    if profiles.is_empty() {
        return Err(ImportError::NotFound(source));
    }
    for (i, profile) in profiles.iter().enumerate() {
        let bookmarks = profile.join("Bookmarks");
        if bookmarks.exists() {
            out.bookmarks.extend(read_bookmarks(source, &bookmarks)?);
        }
        let history = profile.join("History");
        if history.exists() {
            out.history.extend(read_history(
                source,
                &history,
                scratch,
                &format!("history-{i}"),
            )?);
        }
    }
    dedupe(&mut out.bookmarks);
    Ok(out)
}

/// Profile folders: `Default` and `Profile N`, any that hold bookmarks or history.
fn profiles(source: Source, dir: &Path) -> Result<Vec<PathBuf>, ImportError> {
    let entries = fs::read_dir(dir).map_err(|e| source.io_error(dir, e))?;
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            (name == "Default" || name.starts_with("Profile "))
                && (p.join("Bookmarks").exists() || p.join("History").exists())
        })
        .collect();
    found.sort();
    Ok(found)
}

#[derive(Deserialize)]
struct BookmarksFile {
    roots: Roots,
}

#[derive(Deserialize)]
struct Roots {
    bookmark_bar: Option<Node>,
    other: Option<Node>,
    synced: Option<Node>,
}

#[derive(Deserialize)]
struct Node {
    #[serde(default)]
    name: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    children: Vec<Node>,
}

fn read_bookmarks(source: Source, path: &Path) -> Result<Vec<Bookmark>, ImportError> {
    let bytes = fs::read(path).map_err(|e| source.io_error(path, e))?;
    let file: BookmarksFile =
        serde_json::from_slice(&bytes).map_err(|e| ImportError::Bookmarks {
            path: path.to_owned(),
            reason: e.to_string(),
        })?;
    let mut out = Vec::new();
    let roots = [file.roots.bookmark_bar, file.roots.other, file.roots.synced];
    for root in roots.into_iter().flatten() {
        let mut folder = vec![root.name.clone()];
        walk(&root, &mut folder, &mut out);
    }
    Ok(out)
}

fn walk(node: &Node, folder: &mut Vec<String>, out: &mut Vec<Bookmark>) {
    for child in &node.children {
        match child.kind.as_str() {
            "url" => out.push(Bookmark {
                title: child.name.clone(),
                url: child.url.clone(),
                folder: folder.clone(),
            }),
            "folder" => {
                folder.push(child.name.clone());
                walk(child, folder, out);
                folder.pop();
            }
            _ => {}
        }
    }
}

fn read_history(
    source: Source,
    db: &Path,
    scratch: &Path,
    name: &str,
) -> Result<Vec<HistoryEntry>, ImportError> {
    let conn = open_copy(source, db, scratch, name)?;
    let err = history_error(db);
    let mut stmt = conn
        .prepare(
            "SELECT url, title, visit_count, last_visit_time FROM urls \
             WHERE hidden = 0 ORDER BY last_visit_time DESC LIMIT ?1",
        )
        .map_err(&err)?;
    let limit = i64::try_from(MAX_HISTORY).unwrap_or(i64::MAX);
    let rows = stmt
        .query_map([limit], |row| {
            Ok(HistoryEntry {
                url: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                visit_count: u32::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
                last_visit_unix: row.get::<_, i64>(3)? / 1_000_000 - EPOCH_OFFSET,
            })
        })
        .map_err(&err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(&err)
}

/// Drops bookmarks repeated across profiles: same folder and URL.
pub(crate) fn dedupe(bookmarks: &mut Vec<Bookmark>) {
    let mut seen = std::collections::HashSet::new();
    bookmarks.retain(|b| seen.insert((b.folder.clone(), b.url.clone())));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    const BOOKMARKS: &str = r#"{
      "checksum": "x",
      "roots": {
        "bookmark_bar": { "name": "Bookmarks bar", "type": "folder", "children": [
          { "name": "Rust", "type": "url", "url": "https://www.rust-lang.org/" },
          { "name": "Docs", "type": "folder", "children": [
            { "name": "objc2", "type": "url", "url": "https://docs.rs/objc2" }
          ]}
        ]},
        "other": { "name": "Other bookmarks", "type": "folder", "children": [] },
        "synced": { "name": "Mobile bookmarks", "type": "folder", "children": [] }
      },
      "version": 1
    }"#;

    fn history_db(path: &Path) {
        let conn = Connection::open(path).unwrap_or_else(|e| panic!("{e}"));
        let created = conn.execute_batch(
            "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, \
               visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
             INSERT INTO urls VALUES (1, 'https://example.com/', 'Example', 4, 0, 13300000000000000, 0);
             INSERT INTO urls VALUES (2, 'https://hidden.test/', 'Hidden', 1, 0, 13300000000000001, 1);
             INSERT INTO urls VALUES (3, 'chrome://settings/', 'Settings', 9, 0, 13300000000000002, 0);",
        );
        assert!(created.is_ok(), "{created:?}");
    }

    #[test]
    fn reads_every_profile() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Source::Chrome.data_dir(home.path());
        for profile in ["Default", "Profile 1"] {
            let p = dir.join(profile);
            assert!(fs::create_dir_all(&p).is_ok());
            assert!(fs::write(p.join("Bookmarks"), BOOKMARKS).is_ok());
            history_db(&p.join("History"));
        }
        assert!(fs::create_dir_all(dir.join("System Profile")).is_ok());

        let scratch = home.path().join("scratch");
        let data =
            crate::read(Source::Chrome, home.path(), &scratch).unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(data.bookmarks.len(), 2, "deduped across profiles");
        assert_eq!(data.bookmarks[1].url, "https://docs.rs/objc2");
        assert_eq!(data.bookmarks[1].folder, vec!["Bookmarks bar", "Docs"]);

        assert_eq!(
            data.history.len(),
            1,
            "hidden and chrome:// dropped, merged"
        );
        let h = &data.history[0];
        assert_eq!(h.url, "https://example.com/");
        assert_eq!(h.title, "Example");
        assert_eq!(h.visit_count, 8);
        assert_eq!(h.last_visit_unix, 13_300_000_000 - EPOCH_OFFSET);
    }
}
