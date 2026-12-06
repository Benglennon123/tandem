//! The human's visits in the order they made them, read from a history file
//! without changing it. The load-ahead predictor replays them to measure itself.

use std::path::Path;
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};

use crate::store::from_millis;
use crate::{HistoryError, HistoryStore};

/// One visit the human made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    /// The page URL.
    pub url: String,
    /// When the page committed.
    pub at: SystemTime,
}

/// Every visit the human made in the history file at `path`, oldest first.
/// Agent visits are left out. The file is opened read-only, so a running
/// tandem or a newer schema is never touched.
pub fn human_visits(path: &Path) -> Result<Vec<Visit>, HistoryError> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    read(&conn)
}

/// Copies the history file at `from` into `profile`, where [`HistoryStore::open`]
/// finds it, consistent even while a running tandem writes to `from`. Returns
/// the human visits copied. For seeding a benchmark profile.
pub fn copy_into(from: &Path, profile: &Path) -> Result<usize, HistoryError> {
    std::fs::create_dir_all(profile)?;
    let to = profile.join(crate::store::FILE);
    let conn = Connection::open_with_flags(
        from,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
    Ok(read(&conn)?.len())
}

impl HistoryStore {
    /// Every visit the human made, oldest first. Agent visits are left out. Runs
    /// on the caller's thread and holds the store while it reads, so call it off
    /// the main thread.
    pub fn human_visits(&self) -> Result<Vec<Visit>, HistoryError> {
        read(&self.conn())
    }
}

pub(crate) fn read(conn: &Connection) -> Result<Vec<Visit>, HistoryError> {
    let mut stmt = conn.prepare(
        "SELECT p.url, v.visited FROM visits v JOIN places p ON p.id = v.place
         WHERE v.agent IS NULL ORDER BY v.visited, v.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Visit {
            url: r.get(0)?,
            at: from_millis(r.get(1)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::Visitor;

    #[test]
    fn reads_human_visits_in_order() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let t0 = UNIX_EPOCH + Duration::from_secs(1_000_000);
        {
            let store = HistoryStore::open(dir.path())?;
            store.record_visit(
                "https://b.test/",
                "",
                &Visitor::Human,
                t0 + Duration::from_secs(2),
            )?;
            store.record_visit("https://a.test/", "", &Visitor::Human, t0)?;
            let agent = Visitor::Agent("bot".into());
            store.record_visit("https://c.test/", "", &agent, t0 + Duration::from_secs(1))?;
            store.record_visit(
                "https://a.test/",
                "",
                &Visitor::Human,
                t0 + Duration::from_secs(3),
            )?;
        }
        let visits = human_visits(&dir.path().join("history.sqlite"))?;
        assert_eq!(HistoryStore::open(dir.path())?.human_visits()?, visits);
        let urls: Vec<&str> = visits.iter().map(|v| v.url.as_str()).collect();
        assert_eq!(
            urls,
            ["https://a.test/", "https://b.test/", "https://a.test/"]
        );
        assert_eq!(visits[0].at, t0);
        Ok(())
    }

    #[test]
    fn copies_a_history_into_a_profile() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let t0 = UNIX_EPOCH + Duration::from_secs(1_000_000);
        HistoryStore::open(dir.path())?.record_visit("https://a.test/", "", &Visitor::Human, t0)?;
        let profile = dir.path().join("seeded");
        assert_eq!(copy_into(&dir.path().join("history.sqlite"), &profile)?, 1);
        assert_eq!(HistoryStore::open(&profile)?.human_visits()?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_missing_file_is_an_error_not_a_new_file() {
        let dir = tempfile::tempdir().ok();
        let path = dir.as_ref().map(|d| d.path().join("none.sqlite"));
        assert!(path.is_some_and(|p| human_visits(&p).is_err() && !p.exists()));
    }
}
