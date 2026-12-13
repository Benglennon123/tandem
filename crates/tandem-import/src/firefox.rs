//! Firefox and Zen: a `places.sqlite` database (`moz_places`, `moz_historyvisits`,
//! `moz_bookmarks`) per profile under `Profiles`. A Zen profile's sidebar comes
//! first, from `zen`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::sqlite::{history_error, open_copy};
use crate::{Bookmark, HistoryEntry, ImportError, Imported, MAX_HISTORY, Source, chrome, zen};

/// Reads every Firefox or Zen profile under `dir` and merges them.
pub(crate) fn read(source: Source, dir: &Path, scratch: &Path) -> Result<Imported, ImportError> {
    let profiles = profiles(source, dir)?;
    if profiles.is_empty() {
        return Err(ImportError::NotFound(source));
    }
    let mut out = Imported::default();
    for (i, profile) in profiles.iter().enumerate() {
        let db = profile.join("places.sqlite");
        let conn = open_copy(source, &db, scratch, &format!("places-{i}.sqlite"))?;
        if source == Source::Zen {
            let (sidebar, bookmarks) = zen::read_sidebar(profile, &conn);
            out.bookmarks.extend(bookmarks);
            out.sidebar.extend(sidebar);
        }
        out.bookmarks.extend(read_bookmarks(&conn, &db)?);
        out.history.extend(read_history(&conn, &db)?);
    }
    chrome::dedupe(&mut out.bookmarks);
    Ok(out)
}

/// Profile folders under `Profiles` that hold a `places.sqlite` database.
fn profiles(source: Source, dir: &Path) -> Result<Vec<PathBuf>, ImportError> {
    let entries = fs::read_dir(dir).map_err(|e| source.io_error(dir, e))?;
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("places.sqlite").exists())
        .collect();
    found.sort();
    Ok(found)
}

#[derive(Debug)]
struct Row {
    id: i64,
    kind: i64,
    parent: i64,
    position: i64,
    title: String,
    guid: String,
    url: Option<String>,
}

/// Firefox's built-in root folder names, as the human sees them.
fn root_name(guid: &str, title: &str) -> Option<&'static str> {
    match guid {
        "toolbar_____" => Some("Bookmarks toolbar"),
        "menu________" => Some("Bookmarks menu"),
        "unfiled_____" => Some("Other bookmarks"),
        "mobile______" => Some("Mobile bookmarks"),
        "root________" | "tags________" => None,
        _ => match title {
            "toolbar" => Some("Bookmarks toolbar"),
            "menu" => Some("Bookmarks menu"),
            "unfiled" => Some("Other bookmarks"),
            "mobile" => Some("Mobile bookmarks"),
            _ => None,
        },
    }
}

fn read_bookmarks(conn: &Connection, db: &Path) -> Result<Vec<Bookmark>, ImportError> {
    let err = history_error(db);
    let mut stmt = conn
        .prepare(
            "SELECT b.id, b.type, b.parent, b.position, b.title, b.guid, p.url \
             FROM moz_bookmarks b LEFT JOIN moz_places p ON b.fk = p.id \
             ORDER BY b.parent ASC, b.position ASC, b.id ASC",
        )
        .map_err(&err)?;
    let rows: Vec<Row> = stmt
        .query_map([], |r| {
            Ok(Row {
                id: r.get(0)?,
                kind: r.get(1)?,
                parent: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                position: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                title: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                guid: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                url: r.get(6)?,
            })
        })
        .map_err(&err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(&err)?;

    let mut by_parent: HashMap<i64, Vec<&Row>> = HashMap::new();
    let mut root_id = 1_i64;
    for row in &rows {
        if row.guid == "root________" || row.parent == 0 {
            root_id = row.id;
        } else {
            by_parent.entry(row.parent).or_default().push(row);
        }
    }
    for children in by_parent.values_mut() {
        children.sort_by_key(|r| (r.position, r.id));
    }

    let mut out = Vec::new();
    let mut folder = Vec::new();
    walk(root_id, &by_parent, &mut folder, &mut out);
    Ok(out)
}

fn walk(
    parent_id: i64,
    by_parent: &HashMap<i64, Vec<&Row>>,
    folder: &mut Vec<String>,
    out: &mut Vec<Bookmark>,
) {
    let Some(children) = by_parent.get(&parent_id) else {
        return;
    };
    for child in children {
        if child.guid == "tags________" {
            continue;
        }
        match child.kind {
            // TYPE_BOOKMARK = 1
            1 => {
                if let Some(url) = &child.url {
                    out.push(Bookmark {
                        title: child.title.clone(),
                        url: url.clone(),
                        folder: folder.clone(),
                    });
                }
            }
            // TYPE_FOLDER = 2
            2 => {
                let name = root_name(&child.guid, &child.title)
                    .map(str::to_owned)
                    .unwrap_or_else(|| child.title.trim().to_owned());
                let pushed = if !name.is_empty() {
                    folder.push(name);
                    true
                } else {
                    false
                };
                walk(child.id, by_parent, folder, out);
                if pushed {
                    folder.pop();
                }
            }
            _ => {}
        }
    }
}

fn read_history(conn: &Connection, db: &Path) -> Result<Vec<HistoryEntry>, ImportError> {
    let err = history_error(db);
    let mut stmt = conn
        .prepare(
            "SELECT p.url, p.title, p.visit_count, \
             COALESCE(MAX(v.visit_date), p.last_visit_date, 0) AS last \
             FROM moz_places p LEFT JOIN moz_historyvisits v ON v.place_id = p.id \
             WHERE p.hidden = 0 AND (p.visit_count > 0 OR v.id IS NOT NULL) \
             GROUP BY p.id ORDER BY last DESC LIMIT ?1",
        )
        .map_err(&err)?;
    let limit = i64::try_from(MAX_HISTORY).unwrap_or(i64::MAX);
    let rows = stmt
        .query_map([limit], |row| {
            let count = u32::try_from(row.get::<_, i64>(2)?).unwrap_or(0).max(1);
            let last_micros: i64 = row.get(3)?;
            Ok(HistoryEntry {
                url: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                visit_count: count,
                last_visit_unix: last_micros / 1_000_000,
            })
        })
        .map_err(&err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(&err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places_db(path: &Path) {
        let conn = Connection::open(path).unwrap_or_else(|e| panic!("{e}"));
        let created = conn.execute_batch(
            "CREATE TABLE moz_places (
                id INTEGER PRIMARY KEY,
                url TEXT,
                title TEXT,
                visit_count INTEGER DEFAULT 0,
                hidden INTEGER DEFAULT 0,
                last_visit_date INTEGER
             );
             CREATE TABLE moz_historyvisits (
                id INTEGER PRIMARY KEY,
                place_id INTEGER,
                visit_date INTEGER
             );
             CREATE TABLE moz_bookmarks (
                id INTEGER PRIMARY KEY,
                type INTEGER,
                fk INTEGER,
                parent INTEGER,
                position INTEGER,
                title TEXT,
                guid TEXT
             );
             INSERT INTO moz_places VALUES
                (1, 'https://zen-browser.app/', 'Zen Browser', 3, 0, 1700000000000000),
                (2, 'https://www.rust-lang.org/', 'Rust', 0, 0, NULL),
                (3, 'https://docs.rs/objc2', 'objc2', 1, 0, 1700000050000000),
                (4, 'https://hidden.test/', 'Hidden', 5, 1, 1700000090000000),
                (5, 'place:sort=8', 'Most Visited', 0, 0, NULL);
             INSERT INTO moz_historyvisits VALUES
                (1, 1, 1700000000000000),
                (2, 1, 1700000100000000),
                (3, 3, 1700000050000000);
             INSERT INTO moz_bookmarks VALUES
                (1, 2, NULL, 0, 0, '', 'root________'),
                (2, 2, NULL, 1, 0, 'toolbar', 'toolbar_____'),
                (3, 2, NULL, 1, 1, 'tags', 'tags________'),
                (4, 1, 2, 2, 0, 'Rust Lang', 'bm1_________'),
                (5, 2, NULL, 2, 1, 'Docs', 'folder1_____'),
                (6, 1, 3, 5, 0, 'objc2 docs', 'bm2_________'),
                (7, 1, 5, 2, 2, 'Smart', 'bm3_________'),
                (8, 1, 2, 3, 0, 'Tagged', 'tag1________');",
        );
        assert!(created.is_ok(), "{created:?}");
    }

    #[test]
    fn reads_zen_and_firefox_places() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for source in [Source::Zen, Source::Firefox] {
            let dir = source.data_dir(home.path());
            let p1 = dir.join("abc12345.default-release");
            let p2 = dir.join("def67890.dev");
            assert!(fs::create_dir_all(&p1).is_ok());
            assert!(fs::create_dir_all(&p2).is_ok());
            places_db(&p1.join("places.sqlite"));
            places_db(&p2.join("places.sqlite"));

            let data = crate::read(source, home.path(), &home.path().join("scratch"))
                .unwrap_or_else(|e| panic!("{e}"));

            assert_eq!(
                data.bookmarks,
                vec![
                    Bookmark {
                        title: "Rust Lang".into(),
                        url: "https://www.rust-lang.org/".into(),
                        folder: vec!["Bookmarks toolbar".into()],
                    },
                    Bookmark {
                        title: "objc2 docs".into(),
                        url: "https://docs.rs/objc2".into(),
                        folder: vec!["Bookmarks toolbar".into(), "Docs".into()],
                    },
                ]
            );
            assert_eq!(data.history.len(), 2);
            assert_eq!(data.history[0].url, "https://zen-browser.app/");
            assert_eq!(data.history[0].visit_count, 6);
            assert_eq!(data.history[0].last_visit_unix, 1_700_000_100);
            assert_eq!(data.history[1].url, "https://docs.rs/objc2");
            assert_eq!(data.history[1].visit_count, 2);
        }
    }
    #[test]
    fn zen_sidebar_comes_before_bookmarks() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = Source::Zen
            .data_dir(home.path())
            .join("abc12345.Default (release)");
        assert!(fs::create_dir_all(&profile).is_ok());
        places_db(&profile.join("places.sqlite"));
        let session = r#"{
          "spaces": [ { "uuid": "w1", "name": "Work", "position": 1 } ],
          "folders": [ { "id": "f1", "name": "Reading", "parentId": null } ],
          "tabs": [
            { "pinned": true, "zenEssential": true, "zenWorkspace": "w1",
              "entries": [ { "url": "https://mail.test/", "title": "Mail" } ] },
            { "pinned": true, "zenWorkspace": "w1", "groupId": "f1",
              "entries": [ { "url": "https://news.test/", "title": "News" } ] },
            { "pinned": true, "zenWorkspace": "w1",
              "entries": [ { "url": "about:blank" } ] }
          ]
        }"#;
        let written = fs::write(
            profile.join("zen-sessions.jsonlz4"),
            crate::zen::encode_mozlz4(session.as_bytes()),
        );
        assert!(written.is_ok());

        let data = crate::read(Source::Zen, home.path(), &home.path().join("scratch"))
            .unwrap_or_else(|e| panic!("{e}"));

        let folders: Vec<_> = data
            .bookmarks
            .iter()
            .map(|b| (b.url.as_str(), b.folder.join("/")))
            .collect();
        assert_eq!(
            folders,
            [
                ("https://mail.test/", "Essentials".to_owned()),
                ("https://news.test/", "Work/Reading".to_owned()),
                ("https://www.rust-lang.org/", "Bookmarks toolbar".to_owned()),
                ("https://docs.rs/objc2", "Bookmarks toolbar/Docs".to_owned()),
            ]
        );
    }
}
