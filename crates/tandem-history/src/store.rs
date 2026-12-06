//! The SQLite file and the history queries.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::frecency::frecency;
use crate::{HistoryEntry, HistoryError, Visitor};

/// File name inside the profile directory.
pub(crate) const FILE: &str = "history.sqlite";

/// Schema version, kept in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 3;

/// How long a write waits for another connection, such as an import, to finish.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Pages the command bar considers before fuzzy matching, picked by visit count.
const TOP_CANDIDATES: usize = 300;

pub(crate) const SCHEMA: &str = "
CREATE TABLE places (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    human_visits INTEGER NOT NULL DEFAULT 0,
    agent_visits INTEGER NOT NULL DEFAULT 0,
    last_visit INTEGER NOT NULL,
    last_agent TEXT
);
CREATE INDEX places_last_visit ON places (last_visit);
CREATE TABLE visits (
    id INTEGER PRIMARY KEY,
    place INTEGER NOT NULL REFERENCES places (id) ON DELETE CASCADE,
    visited INTEGER NOT NULL,
    agent TEXT
);
CREATE INDEX visits_place ON visits (place);
CREATE INDEX visits_visited ON visits (visited);
";

/// Version 2: bookmarks brought in from other browsers, and which imports are merged.
const SCHEMA_V2: &str = "
CREATE TABLE bookmarks (
    url TEXT PRIMARY KEY,
    title TEXT NOT NULL DEFAULT '',
    folder TEXT NOT NULL DEFAULT ''
);
CREATE TABLE imports (
    source TEXT PRIMARY KEY,
    imported_at INTEGER NOT NULL
);
";

const ENTRY_COLUMNS: &str = "url, title, human_visits, agent_visits, last_visit, last_agent";

/// Browsing history for one profile.
///
/// Cheap to share behind an `Arc`. Every call takes a lock for its own duration.
pub struct HistoryStore {
    conn: Mutex<Connection>,
}

impl std::fmt::Debug for HistoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryStore").finish_non_exhaustive()
    }
}

impl HistoryStore {
    /// Opens `<profile>/history.sqlite`, creating the directory and file if needed.
    pub fn open(profile: &Path) -> Result<Self, HistoryError> {
        std::fs::create_dir_all(profile)?;
        let conn = Connection::open(profile.join(FILE))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Safe with WAL: a crash may lose the last commits but never corrupts the file,
        // and commits skip an fsync each.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    /// An empty store that lives only in memory. For tests and as a fallback.
    pub fn in_memory() -> Result<Self, HistoryError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, HistoryError> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(SCHEMA)?;
        }
        if version < 2 {
            conn.execute_batch(SCHEMA_V2)?;
        }
        if version < 3 {
            conn.execute_batch(crate::agents::SCHEMA_V3)?;
        }
        if version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records one committed top-level navigation.
    ///
    /// An empty `title` keeps the title the page had before.
    pub fn record_visit(
        &self,
        url: &str,
        title: &str,
        visitor: &Visitor,
        at: SystemTime,
    ) -> Result<(), HistoryError> {
        let at = millis(at);
        let agent = agent_name(visitor);
        let (human, by_agent) = if visitor.is_agent() { (0, 1) } else { (1, 0) };
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let place: i64 = tx.query_row(
            "INSERT INTO places (url, title, human_visits, agent_visits, last_visit, last_agent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (url) DO UPDATE SET
                 title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE title END,
                 human_visits = human_visits + excluded.human_visits,
                 agent_visits = agent_visits + excluded.agent_visits,
                 last_agent = CASE WHEN excluded.last_visit >= last_visit
                     THEN excluded.last_agent ELSE last_agent END,
                 last_visit = max(last_visit, excluded.last_visit)
             RETURNING id",
            params![url, title, human, by_agent, at, agent],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO visits (place, visited, agent) VALUES (?1, ?2, ?3)",
            params![place, at, agent],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Sets the title of a page already in history. Does nothing for unknown URLs.
    pub fn set_title(&self, url: &str, title: &str) -> Result<(), HistoryError> {
        if title.trim().is_empty() {
            return Ok(());
        }
        self.conn().execute(
            "UPDATE places SET title = ?2 WHERE url = ?1",
            params![url, title],
        )?;
        Ok(())
    }

    /// One page by URL.
    pub fn get(&self, url: &str) -> Result<Option<HistoryEntry>, HistoryError> {
        let sql = format!("SELECT {ENTRY_COLUMNS} FROM places WHERE url = ?1");
        Ok(self.conn().query_row(&sql, [url], entry).optional()?)
    }

    /// Pages for the history view, most recent first.
    ///
    /// Every word of `query` must appear in the URL or title, ignoring case.
    /// An empty query lists everything.
    pub fn recent(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>, HistoryError> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| format!("%{}%", escape_like(w)))
            .collect();
        let mut sql = format!("SELECT {ENTRY_COLUMNS} FROM places");
        for i in 0..words.len() {
            sql.push_str(if i == 0 { " WHERE " } else { " AND " });
            let n = i + 1;
            sql.push_str(&format!(
                "(url LIKE ?{n} ESCAPE '\\' OR title LIKE ?{n} ESCAPE '\\')"
            ));
        }
        sql.push_str(&format!(
            " ORDER BY last_visit DESC LIMIT {}",
            limit_sql(limit)
        ));
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(&words), entry)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Pages the command bar should fuzzy match against `query`, by frecency at `now`.
    ///
    /// That is the most visited pages, plus recent pages that contain the query as
    /// written, so a rare page is still found by a word it contains.
    pub fn candidates(
        &self,
        query: &str,
        now: SystemTime,
    ) -> Result<Vec<HistoryEntry>, HistoryError> {
        let sql = format!(
            "SELECT {ENTRY_COLUMNS} FROM places
             ORDER BY human_visits * 4 + agent_visits DESC, last_visit DESC LIMIT {}",
            limit_sql(TOP_CANDIDATES)
        );
        let mut out: Vec<HistoryEntry> = {
            let conn = self.conn();
            let mut stmt = conn.prepare(&sql)?;
            stmt.query_map([], entry)?.collect::<Result<_, _>>()?
        };
        if !query.trim().is_empty() {
            let mut seen: HashSet<String> = out.iter().map(|e| e.url.clone()).collect();
            let extra = self.recent(query, TOP_CANDIDATES / 3)?;
            out.extend(extra.into_iter().filter(|e| seen.insert(e.url.clone())));
            let marks = self.bookmarks(query, TOP_CANDIDATES / 3)?;
            out.extend(marks.into_iter().filter(|e| seen.insert(e.url.clone())));
        }
        out.sort_by(|a, b| frecency(b, now).total_cmp(&frecency(a, now)));
        Ok(out)
    }

    /// Removes a page, all its visits, and an imported bookmark for it.
    pub fn remove(&self, url: &str) -> Result<(), HistoryError> {
        let conn = self.conn();
        conn.execute("DELETE FROM places WHERE url = ?1", [url])?;
        conn.execute("DELETE FROM bookmarks WHERE url = ?1", [url])?;
        tracing::debug!("history entry removed");
        Ok(())
    }

    /// Clears history: visits since `since`, or everything with `None`.
    ///
    /// Pages keep the visits made before `since`, with their counts and last visit
    /// recomputed. Pages left with no visits go.
    pub fn clear(&self, since: Option<SystemTime>) -> Result<(), HistoryError> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        match since {
            None => {
                tx.execute("DELETE FROM visits", [])?;
                tx.execute("DELETE FROM places", [])?;
            }
            Some(since) => {
                tx.execute("DELETE FROM visits WHERE visited >= ?1", [millis(since)])?;
                tx.execute(
                    "UPDATE places SET
                        human_visits = (SELECT count(*) FROM visits v
                            WHERE v.place = places.id AND v.agent IS NULL),
                        agent_visits = (SELECT count(*) FROM visits v
                            WHERE v.place = places.id AND v.agent IS NOT NULL),
                        last_agent = (SELECT v.agent FROM visits v WHERE v.place = places.id
                            ORDER BY v.visited DESC LIMIT 1),
                        last_visit = coalesce((SELECT max(v.visited) FROM visits v
                            WHERE v.place = places.id), last_visit)
                     WHERE last_visit >= ?1",
                    [millis(since)],
                )?;
                tx.execute(
                    "DELETE FROM places WHERE human_visits + agent_visits = 0",
                    [],
                )?;
            }
        }
        tx.commit()?;
        tracing::info!(all = since.is_none(), "history cleared");
        Ok(())
    }
}

fn agent_name(visitor: &Visitor) -> Option<&str> {
    match visitor {
        Visitor::Human => None,
        Visitor::Agent(name) => Some(name.as_str()),
    }
}

fn entry(row: &Row<'_>) -> rusqlite::Result<HistoryEntry> {
    let agent: Option<String> = row.get(5)?;
    Ok(HistoryEntry {
        url: row.get(0)?,
        title: row.get(1)?,
        human_visits: row.get(2)?,
        agent_visits: row.get(3)?,
        last_visit: from_millis(row.get(4)?),
        last_visitor: agent.map_or(Visitor::Human, Visitor::Agent),
    })
}

pub(crate) fn millis(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub(crate) fn from_millis(ms: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(u64::try_from(ms).unwrap_or(0))
}

pub(crate) fn limit_sql(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

/// Escapes `%`, `_` and the escape character itself for a `LIKE ... ESCAPE '\'`.
pub(crate) fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn agent(name: &str) -> Visitor {
        Visitor::Agent(name.into())
    }

    fn urls(entries: &[HistoryEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.url.as_str()).collect()
    }

    #[test]
    fn records_counts_title_time_and_visitor() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        p.record_visit("https://a.test/", "A", &Visitor::Human, t0)?;
        p.record_visit("https://a.test/", "", &agent("Claude"), t0 + HOUR)?;
        p.record_visit("https://a.test/", "", &Visitor::Human, t0 + HOUR * 2)?;
        let e = p.get("https://a.test/")?;
        let e = e.as_ref();
        assert_eq!(e.map(|e| e.title.as_str()), Some("A"));
        assert_eq!(e.map(|e| (e.human_visits, e.agent_visits)), Some((2, 1)));
        assert_eq!(e.map(HistoryEntry::visit_count), Some(3));
        assert_eq!(e.map(|e| e.last_visit), Some(t0 + HOUR * 2));
        assert_eq!(e.map(|e| e.last_visitor.clone()), Some(Visitor::Human));
        Ok(())
    }

    #[test]
    fn last_visitor_follows_the_latest_visit() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        p.record_visit("https://a.test/", "", &Visitor::Human, t0)?;
        p.record_visit("https://a.test/", "", &agent("Codex"), t0 + HOUR)?;
        // An older visit arriving late does not change who was last.
        p.record_visit("https://a.test/", "", &Visitor::Human, t0 - HOUR)?;
        let e = p.get("https://a.test/")?;
        assert_eq!(e.map(|e| e.last_visitor), Some(agent("Codex")));
        Ok(())
    }

    #[test]
    fn set_title_updates_known_pages_only() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        p.record_visit("https://a.test/", "", &Visitor::Human, SystemTime::now())?;
        p.set_title("https://a.test/", "Hello")?;
        p.set_title("https://a.test/", "  ")?;
        p.set_title("https://unknown.test/", "Nope")?;
        assert_eq!(
            p.get("https://a.test/")?.map(|e| e.title),
            Some("Hello".into())
        );
        assert_eq!(p.get("https://unknown.test/")?, None);
        Ok(())
    }

    #[test]
    fn recent_is_newest_first_and_filters_by_every_word() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        let t0 = UNIX_EPOCH + DAY * 1000;
        p.record_visit("https://docs.rs/serde", "serde docs", &Visitor::Human, t0)?;
        p.record_visit(
            "https://github.com/serde-rs",
            "GitHub",
            &Visitor::Human,
            t0 + HOUR,
        )?;
        p.record_visit(
            "https://example.test/",
            "Example",
            &Visitor::Human,
            t0 + HOUR * 2,
        )?;
        assert_eq!(
            urls(&p.recent("", 10)?),
            [
                "https://example.test/",
                "https://github.com/serde-rs",
                "https://docs.rs/serde"
            ]
        );
        assert_eq!(
            urls(&p.recent("SERDE", 10)?),
            ["https://github.com/serde-rs", "https://docs.rs/serde"]
        );
        assert_eq!(
            urls(&p.recent("serde docs", 10)?),
            ["https://docs.rs/serde"]
        );
        assert_eq!(p.recent("", 1)?.len(), 1);
        Ok(())
    }

    #[test]
    fn like_wildcards_in_the_query_are_literal() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        p.record_visit("https://a.test/x", "", &Visitor::Human, SystemTime::now())?;
        p.record_visit(
            "https://a.test/100%",
            "",
            &Visitor::Human,
            SystemTime::now(),
        )?;
        assert_eq!(urls(&p.recent("%", 10)?), ["https://a.test/100%"]);
        assert!(p.recent("_", 10)?.is_empty());
        Ok(())
    }

    #[test]
    fn candidates_rank_by_frecency() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        let now = UNIX_EPOCH + DAY * 1000;
        // Visited often, but long ago.
        for _ in 0..3 {
            p.record_visit("https://old.test/", "", &Visitor::Human, now - DAY * 200)?;
        }
        // Visited a few times, recently.
        for _ in 0..2 {
            p.record_visit("https://fresh.test/", "", &Visitor::Human, now - HOUR)?;
        }
        // Crawled by an agent many times, recently.
        for _ in 0..6 {
            p.record_visit("https://crawled.test/", "", &agent("Claude"), now - HOUR)?;
        }
        assert_eq!(
            urls(&p.candidates("", now)?),
            [
                "https://fresh.test/",
                "https://crawled.test/",
                "https://old.test/"
            ]
        );
        Ok(())
    }

    #[test]
    fn candidates_include_rare_pages_that_contain_the_query() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        let now = SystemTime::now();
        for i in 0..TOP_CANDIDATES {
            let url = format!("https://busy{i}.test/");
            p.record_visit(&url, "", &Visitor::Human, now)?;
            p.record_visit(&url, "", &Visitor::Human, now)?;
        }
        p.record_visit("https://rare.test/", "", &Visitor::Human, now)?;
        assert!(!urls(&p.candidates("", now)?).contains(&"https://rare.test/"));
        assert!(urls(&p.candidates("rare", now)?).contains(&"https://rare.test/"));
        Ok(())
    }

    #[test]
    fn remove_drops_a_page() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        p.record_visit("https://a.test/", "", &Visitor::Human, SystemTime::now())?;
        p.record_visit("https://b.test/", "", &Visitor::Human, SystemTime::now())?;
        p.remove("https://a.test/")?;
        assert_eq!(urls(&p.recent("", 10)?), ["https://b.test/"]);
        Ok(())
    }

    #[test]
    fn clear_since_keeps_older_visits_and_recounts() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        let now = UNIX_EPOCH + DAY * 1000;
        p.record_visit("https://both.test/", "", &Visitor::Human, now - DAY)?;
        p.record_visit("https://both.test/", "", &agent("Claude"), now - HOUR / 2)?;
        p.record_visit("https://new.test/", "", &Visitor::Human, now - HOUR / 4)?;
        p.record_visit("https://old.test/", "", &agent("Claude"), now - DAY * 3)?;
        p.clear(Some(now - HOUR))?;

        assert_eq!(p.get("https://new.test/")?, None);
        let both = p.get("https://both.test/")?;
        let both = both.as_ref();
        assert_eq!(both.map(|e| (e.human_visits, e.agent_visits)), Some((1, 0)));
        assert_eq!(both.map(|e| e.last_visit), Some(now - DAY));
        assert_eq!(both.map(|e| e.last_visitor.clone()), Some(Visitor::Human));
        let old = p.get("https://old.test/")?;
        assert_eq!(old.map(|e| e.last_visitor), Some(agent("Claude")));
        Ok(())
    }

    #[test]
    fn clear_all_empties_history() -> Result<(), HistoryError> {
        let p = HistoryStore::in_memory()?;
        p.record_visit("https://a.test/", "", &Visitor::Human, SystemTime::now())?;
        p.clear(None)?;
        assert!(p.recent("", 10)?.is_empty());
        Ok(())
    }

    #[test]
    fn history_persists_in_the_profile() -> Result<(), HistoryError> {
        let dir = tempfile::tempdir()?;
        let profile = dir.path().join("profile");
        {
            let p = HistoryStore::open(&profile)?;
            p.record_visit("https://a.test/", "A", &agent("Claude"), SystemTime::now())?;
        }
        let p = HistoryStore::open(&profile)?;
        let e = p.get("https://a.test/")?;
        assert_eq!(
            e.map(|e| (e.title, e.last_visitor)),
            Some(("A".into(), agent("Claude")))
        );
        assert!(profile.join(FILE).exists());
        Ok(())
    }
}
