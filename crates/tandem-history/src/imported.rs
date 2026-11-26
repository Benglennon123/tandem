//! Pages and bookmarks brought in from other browsers.
//!
//! An import merges its pages into history as the human's visits, so the command
//! bar ranks the human's old sites from the first day. Its bookmarks go in their own
//! table. They are search results only: they match what the human types, but never
//! show in the history view or before anything is typed. There is still no
//! bookmarks feature. See ADR 0015.
//!
//! Each import is merged once, keyed by its source and time. Clearing history does
//! not forget that, so an import never comes back after the human cleared it.

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{OptionalExtension, params};

use crate::store::{escape_like, from_millis, limit_sql, millis};
use crate::{HistoryEntry, HistoryError, HistoryStore, Visitor};

/// One page from another browser's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedPage {
    /// The page URL.
    pub url: String,
    /// Its last known title. May be empty.
    pub title: String,
    /// How many times the human visited it there.
    pub visits: u32,
    /// The last visit there.
    pub last_visit: SystemTime,
}

/// One bookmark from another browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedBookmark {
    /// Its URL.
    pub url: String,
    /// Its title. May be empty.
    pub title: String,
    /// The folders it sat in, joined with " / ". May be empty.
    pub folder: String,
}

/// One browser's import, ready to merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// A stable key for the browser, such as `chrome`.
    pub source: String,
    /// When the import was read.
    pub imported_at: SystemTime,
    /// Its history.
    pub pages: Vec<ImportedPage>,
    /// Its bookmarks.
    pub bookmarks: Vec<ImportedBookmark>,
}

impl HistoryStore {
    /// Merges `import` into history. Returns false, and changes nothing, when the
    /// same import was merged before.
    ///
    /// Visit counts add to what is there and the newest visit wins. A page keeps the
    /// title it has, unless it has none.
    pub fn merge_import(&self, import: &Import) -> Result<bool, HistoryError> {
        let at = millis(import.imported_at);
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let merged: Option<i64> = tx
            .query_row(
                "SELECT imported_at FROM imports WHERE source = ?1",
                [&import.source],
                |r| r.get(0),
            )
            .optional()?;
        if merged == Some(at) {
            return Ok(false);
        }
        {
            let mut place = tx.prepare(
                "INSERT INTO places (url, title, human_visits, agent_visits, last_visit)
                 VALUES (?1, ?2, ?3, 0, ?4)
                 ON CONFLICT (url) DO UPDATE SET
                     title = CASE WHEN title = '' THEN excluded.title ELSE title END,
                     human_visits = human_visits + excluded.human_visits,
                     last_agent = CASE WHEN excluded.last_visit > last_visit
                         THEN NULL ELSE last_agent END,
                     last_visit = max(last_visit, excluded.last_visit)
                 RETURNING id",
            )?;
            let mut visit =
                tx.prepare("INSERT INTO visits (place, visited, agent) VALUES (?1, ?2, NULL)")?;
            for page in &import.pages {
                let when = millis(page.last_visit);
                let id: i64 = place.query_row(
                    params![page.url, page.title, page.visits.max(1), when],
                    |r| r.get(0),
                )?;
                // One visit row, so clearing a time range treats the page like any other.
                visit.execute(params![id, when])?;
            }
            let mut mark = tx.prepare(
                "INSERT INTO bookmarks (url, title, folder) VALUES (?1, ?2, ?3)
                 ON CONFLICT (url) DO UPDATE SET
                     title = CASE WHEN title = '' THEN excluded.title ELSE title END,
                     folder = CASE WHEN folder = '' THEN excluded.folder ELSE folder END",
            )?;
            for b in &import.bookmarks {
                mark.execute(params![b.url, b.title, b.folder])?;
            }
            tx.execute(
                "INSERT INTO imports (source, imported_at) VALUES (?1, ?2)
                 ON CONFLICT (source) DO UPDATE SET imported_at = excluded.imported_at",
                params![import.source, at],
            )?;
        }
        tx.commit()?;
        tracing::info!(
            source = %import.source,
            pages = import.pages.len(),
            bookmarks = import.bookmarks.len(),
            "import merged into history"
        );
        Ok(true)
    }

    /// Imported bookmarks whose URL or title contains every word of `query`, as
    /// entries with no visits. Bookmarks already in history are left out, since
    /// their history entry stands for them.
    pub fn bookmarks(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>, HistoryError> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| format!("%{}%", escape_like(w)))
            .collect();
        let mut sql = String::from(
            "SELECT url, title FROM bookmarks b
             WHERE NOT EXISTS (SELECT 1 FROM places p WHERE p.url = b.url)",
        );
        for i in 1..=words.len() {
            sql.push_str(&format!(
                " AND (url LIKE ?{i} ESCAPE '\\' OR title LIKE ?{i} ESCAPE '\\' \
                 OR folder LIKE ?{i} ESCAPE '\\')"
            ));
        }
        sql.push_str(&format!(" ORDER BY title LIMIT {}", limit_sql(limit)));
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(&words), |r| {
            Ok(HistoryEntry {
                url: r.get(0)?,
                title: r.get(1)?,
                human_visits: 0,
                agent_visits: 0,
                last_visit: from_millis(0),
                last_visitor: Visitor::Human,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// Seconds since the Unix epoch as a time. Negative or absurd values become the epoch.
#[must_use]
pub fn from_unix_secs(secs: i64) -> SystemTime {
    UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(secs).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn page(url: &str, title: &str, visits: u32, at: SystemTime) -> ImportedPage {
        ImportedPage {
            url: url.into(),
            title: title.into(),
            visits,
            last_visit: at,
        }
    }

    fn import(at: SystemTime, pages: Vec<ImportedPage>) -> Import {
        Import {
            source: "chrome".into(),
            imported_at: at,
            pages,
            bookmarks: vec![ImportedBookmark {
                url: "https://docs.rs/".into(),
                title: "Docs.rs".into(),
                folder: "Rust".into(),
            }],
        }
    }

    #[test]
    fn pages_add_to_history_as_human_visits() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        s.record_visit(
            "https://a.test/",
            "Mine",
            &Visitor::Agent("Claude".into()),
            t0,
        )?;
        let merged = s.merge_import(&import(
            t0,
            vec![
                page("https://a.test/", "Theirs", 7, t0 + DAY),
                page("https://b.test/", "B", 2, t0 - DAY),
            ],
        ))?;
        assert!(merged);
        let a = s.get("https://a.test/")?;
        let a = a.as_ref();
        assert_eq!(a.map(|e| e.title.as_str()), Some("Mine"));
        assert_eq!(a.map(|e| (e.human_visits, e.agent_visits)), Some((7, 1)));
        assert_eq!(a.map(|e| e.last_visit), Some(t0 + DAY));
        assert_eq!(a.map(|e| e.last_visitor.clone()), Some(Visitor::Human));
        assert_eq!(s.get("https://b.test/")?.map(|e| e.human_visits), Some(2));
        Ok(())
    }

    #[test]
    fn the_same_import_merges_once() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        let i = import(t0, vec![page("https://a.test/", "A", 3, t0)]);
        assert!(s.merge_import(&i)?);
        assert!(!s.merge_import(&i)?);
        assert_eq!(s.get("https://a.test/")?.map(|e| e.human_visits), Some(3));
        Ok(())
    }

    #[test]
    fn clearing_history_does_not_bring_an_import_back() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        let i = import(t0, vec![page("https://a.test/", "A", 3, t0)]);
        s.merge_import(&i)?;
        s.clear(None)?;
        assert!(!s.merge_import(&i)?);
        assert_eq!(s.get("https://a.test/")?, None);
        Ok(())
    }

    #[test]
    fn bookmarks_match_by_word_and_join_candidates() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        s.merge_import(&import(t0, Vec::new()))?;
        let found = s.bookmarks("rust", 10)?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].url, "https://docs.rs/");
        assert_eq!(found[0].visit_count(), 0);
        assert!(s.bookmarks("python", 10)?.is_empty());
        assert!(s.recent("", 10)?.is_empty());
        let urls: Vec<String> = s
            .candidates("docs", t0)?
            .into_iter()
            .map(|e| e.url)
            .collect();
        assert_eq!(urls, vec!["https://docs.rs/".to_owned()]);
        assert!(s.candidates("", t0)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_version_1_file_gains_the_import_tables() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        {
            let conn = rusqlite::Connection::open(dir.path().join("history.sqlite"))?;
            conn.execute_batch(crate::store::SCHEMA)?;
            conn.pragma_update(None, "user_version", 1)?;
            conn.execute(
                "INSERT INTO places (url, title, human_visits, last_visit) VALUES ('https://a.test/', 'A', 1, 5)",
                [],
            )?;
        }
        let s = HistoryStore::open(dir.path())?;
        assert_eq!(s.get("https://a.test/")?.map(|e| e.human_visits), Some(1));
        assert!(s.merge_import(&import(UNIX_EPOCH + DAY, Vec::new()))?);
        drop(s);
        let s = HistoryStore::open(dir.path())?;
        assert_eq!(s.bookmarks("", 10)?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_visited_bookmark_shows_once() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        s.merge_import(&import(t0, Vec::new()))?;
        s.record_visit("https://docs.rs/", "Docs.rs", &Visitor::Human, t0)?;
        assert!(s.bookmarks("docs", 10)?.is_empty());
        assert_eq!(s.candidates("docs", t0)?.len(), 1);
        s.remove("https://docs.rs/")?;
        assert!(s.candidates("docs", t0)?.is_empty());
        Ok(())
    }
}
