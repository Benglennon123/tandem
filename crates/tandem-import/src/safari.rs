//! Safari: `Bookmarks.plist` and the `History.db` SQLite database.
//!
//! Both live in `~/Library/Safari`, which needs Full Disk Access.

use std::fs;
use std::path::Path;

use plist::{Dictionary, Value};

use crate::sqlite::{history_error, open_copy};
use crate::{Bookmark, HistoryEntry, ImportError, Imported, MAX_HISTORY, Source};

/// Seconds from the Unix epoch to 2001-01-01, Safari's epoch.
const EPOCH_OFFSET: f64 = 978_307_200.0;

/// Reads Safari's bookmarks and history from `dir`.
pub(crate) fn read(dir: &Path, scratch: &Path) -> Result<Imported, ImportError> {
    // Listing the folder is the cheapest way to learn whether we have access.
    fs::read_dir(dir).map_err(|e| Source::Safari.io_error(dir, e))?;
    let bookmarks_path = dir.join("Bookmarks.plist");
    let history_path = dir.join("History.db");
    if !bookmarks_path.exists() && !history_path.exists() {
        return Err(ImportError::NotFound(Source::Safari));
    }
    let mut out = Imported::default();
    if bookmarks_path.exists() {
        out.bookmarks = read_bookmarks(&bookmarks_path)?;
    }
    if history_path.exists() {
        out.history = read_history(&history_path, scratch)?;
    }
    Ok(out)
}

fn read_bookmarks(path: &Path) -> Result<Vec<Bookmark>, ImportError> {
    let bytes = fs::read(path).map_err(|e| Source::Safari.io_error(path, e))?;
    let root =
        Value::from_reader(std::io::Cursor::new(bytes)).map_err(|e| ImportError::Bookmarks {
            path: path.to_owned(),
            reason: e.to_string(),
        })?;
    let mut out = Vec::new();
    if let Some(dict) = root.as_dictionary() {
        walk(dict, &mut Vec::new(), &mut out);
    }
    Ok(out)
}

fn text<'a>(dict: &'a Dictionary, key: &str) -> &'a str {
    dict.get(key).and_then(Value::as_string).unwrap_or_default()
}

/// Safari's names for its top-level folders, as the human sees them.
fn folder_name(title: &str) -> &str {
    match title {
        "BookmarksBar" => "Favorites",
        "BookmarksMenu" => "Bookmarks menu",
        other => other,
    }
}

fn walk(list: &Dictionary, folder: &mut Vec<String>, out: &mut Vec<Bookmark>) {
    let Some(children) = list.get("Children").and_then(Value::as_array) else {
        return;
    };
    for child in children.iter().filter_map(Value::as_dictionary) {
        match text(child, "WebBookmarkType") {
            "WebBookmarkTypeLeaf" => {
                let title = child
                    .get("URIDictionary")
                    .and_then(Value::as_dictionary)
                    .map(|d| text(d, "title"))
                    .unwrap_or_default();
                out.push(Bookmark {
                    title: title.to_owned(),
                    url: text(child, "URLString").to_owned(),
                    folder: folder.clone(),
                });
            }
            "WebBookmarkTypeList" => {
                let title = text(child, "Title");
                // The reading list is a queue, not bookmarks.
                if title == "com.apple.ReadingList" {
                    continue;
                }
                folder.push(folder_name(title).to_owned());
                walk(child, folder, out);
                folder.pop();
            }
            _ => {}
        }
    }
}

fn read_history(db: &Path, scratch: &Path) -> Result<Vec<HistoryEntry>, ImportError> {
    let conn = open_copy(Source::Safari, db, scratch, "safari-history.db")?;
    let err = history_error(db);
    // SQLite takes bare columns from the row that holds the MAX, so the title is the
    // one from the latest visit.
    let mut stmt = conn
        .prepare(
            "SELECT i.url, v.title, i.visit_count, MAX(v.visit_time) AS last \
             FROM history_items i JOIN history_visits v ON v.history_item = i.id \
             GROUP BY i.id ORDER BY last DESC LIMIT ?1",
        )
        .map_err(&err)?;
    let limit = i64::try_from(MAX_HISTORY).unwrap_or(i64::MAX);
    let rows = stmt
        .query_map([limit], |row| {
            let at: f64 = row.get(3)?;
            Ok(HistoryEntry {
                url: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                visit_count: u32::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
                // Truncating to whole seconds is intended.
                #[allow(clippy::cast_possible_truncation)]
                last_visit_unix: (at + EPOCH_OFFSET) as i64,
            })
        })
        .map_err(&err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(&err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn leaf(title: &str, url: &str) -> Value {
        let mut uri = Dictionary::new();
        uri.insert("title".into(), title.into());
        let mut d = Dictionary::new();
        d.insert("WebBookmarkType".into(), "WebBookmarkTypeLeaf".into());
        d.insert("URLString".into(), url.into());
        d.insert("URIDictionary".into(), Value::Dictionary(uri));
        Value::Dictionary(d)
    }

    fn list(title: &str, children: Vec<Value>) -> Value {
        let mut d = Dictionary::new();
        d.insert("WebBookmarkType".into(), "WebBookmarkTypeList".into());
        d.insert("Title".into(), title.into());
        d.insert("Children".into(), Value::Array(children));
        Value::Dictionary(d)
    }

    #[test]
    fn reads_bookmarks_and_history() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Source::Safari.data_dir(home.path());
        assert!(fs::create_dir_all(&dir).is_ok());

        let root = list(
            "",
            vec![
                list(
                    "BookmarksBar",
                    vec![
                        leaf("Rust", "https://www.rust-lang.org/"),
                        list("Docs", vec![leaf("objc2", "https://docs.rs/objc2")]),
                    ],
                ),
                list(
                    "com.apple.ReadingList",
                    vec![leaf("Later", "https://later.test/")],
                ),
                leaf("Local", "file:///tmp/x.html"),
            ],
        );
        let written = root.to_file_binary(dir.join("Bookmarks.plist"));
        assert!(written.is_ok(), "{written:?}");

        let conn = Connection::open(dir.join("History.db")).unwrap_or_else(|e| panic!("{e}"));
        let created = conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE history_items (id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
             CREATE TABLE history_visits (id INTEGER PRIMARY KEY, history_item INTEGER,
               visit_time REAL, title TEXT);
             INSERT INTO history_items VALUES (1, 'https://example.com/', 3);
             INSERT INTO history_visits VALUES (1, 1, 100.0, 'Old title');
             INSERT INTO history_visits VALUES (2, 1, 200.5, 'New title');",
        );
        assert!(created.is_ok(), "{created:?}");

        let data = crate::read(Source::Safari, home.path(), &home.path().join("scratch"))
            .unwrap_or_else(|e| panic!("{e}"));
        drop(conn);

        let urls: Vec<_> = data.bookmarks.iter().map(|b| b.url.as_str()).collect();
        assert_eq!(
            urls,
            ["https://www.rust-lang.org/", "https://docs.rs/objc2"]
        );
        assert_eq!(data.bookmarks[1].folder, vec!["Favorites", "Docs"]);

        assert_eq!(data.history.len(), 1);
        assert_eq!(data.history[0].title, "New title");
        assert_eq!(data.history[0].visit_count, 3);
        assert_eq!(data.history[0].last_visit_unix, 978_307_400);
    }
}
