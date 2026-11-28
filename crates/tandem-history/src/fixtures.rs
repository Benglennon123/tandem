//! Synthetic history for perf tests and benchmarks. Behind the `fixtures`
//! feature, so the app never builds it.
//!
//! SQLite makes every row in one statement, which is many times quicker than
//! recording or importing the same rows one by one.

use std::time::SystemTime;

use rusqlite::params;

use crate::store::millis;
use crate::{HistoryError, HistoryStore};

/// Words the synthetic URLs and titles are made of.
pub const WORDS: [&str; 32] = [
    "rust", "notes", "github", "issue", "docs", "search", "news", "recipe", "travel", "music",
    "video", "design", "review", "pull", "release", "guide", "api", "blog", "forum", "weather",
    "maps", "shop", "cart", "account", "settings", "calendar", "mail", "photo", "sheet", "deck",
    "board", "wiki",
];

impl HistoryStore {
    /// Adds `pages` made-up pages, each with one human visit row, and `bookmarks`
    /// imported bookmarks. The same counts always make the same rows.
    ///
    /// Pages spread over 400 sites and the year before `now`. One in a hundred was
    /// visited 200 times, one in ten 20 times, the rest once, as in a real profile.
    pub fn seed_synthetic(
        &self,
        pages: usize,
        bookmarks: usize,
        now: SystemTime,
    ) -> Result<(), HistoryError> {
        let words: Vec<String> = WORDS
            .iter()
            .enumerate()
            .map(|(k, w)| format!("({k}, '{w}')"))
            .collect();
        let cte = format!(
            "WITH RECURSIVE
                n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i + 1 < ?1),
                w(k, word) AS (VALUES {})",
            words.join(", ")
        );
        let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            &format!(
                "{cte}
                INSERT INTO places (url, title, human_visits, agent_visits, last_visit)
                SELECT
                    'https://' || a.word || (i % 400) || '.example/' || b.word || '/'
                        || c.word || '/' || i,
                    d.word || ' ' || e.word || ' ' || f.word || ' ' || i,
                    CASE WHEN i % 100 = 0 THEN 200 WHEN i % 100 < 10 THEN 20 ELSE 1 END,
                    0,
                    ?2 - (i * 7919 % 31536000) * 1000
                FROM n
                JOIN w a ON a.k = i % 32
                JOIN w b ON b.k = (i / 7) % 32
                JOIN w c ON c.k = (i / 131) % 32
                JOIN w d ON d.k = (i / 3) % 32
                JOIN w e ON e.k = (i / 17) % 32
                JOIN w f ON f.k = (i / 257) % 32"
            ),
            params![count(pages), millis(now)],
        )?;
        tx.execute(
            "INSERT INTO visits (place, visited, agent) SELECT id, last_visit, NULL FROM places",
            [],
        )?;
        tx.execute(
            &format!(
                "{cte}
                INSERT OR IGNORE INTO bookmarks (url, title, folder)
                SELECT 'https://marks' || i || '.example/' || b.word,
                    a.word || ' ' || b.word || ' bookmark', 'Bar'
                FROM n
                JOIN w a ON a.k = i % 32
                JOIN w b ON b.k = (i / 5) % 32"
            ),
            params![count(bookmarks)],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_the_rows_asked_for() -> anyhow::Result<()> {
        let store = HistoryStore::in_memory()?;
        let now = SystemTime::now();
        store.seed_synthetic(1_000, 50, now)?;
        assert_eq!(store.recent("", 2_000)?.len(), 1_000);
        assert_eq!(store.bookmarks("bookmark", 100)?.len(), 50);
        let top = store.candidates("", now)?;
        assert_eq!(top[0].human_visits, 200);
        Ok(())
    }
}
