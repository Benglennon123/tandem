//! Agent history: what each agent did, kept for the agents page. See ADR 0046.
//!
//! A task is one agent connection. Its lines are the trail's lines, worded and with
//! secrets already left out by the broker, so nothing here is more than the human
//! saw in the agent panel. Each line belongs to a run, one script, numbered from 1.
//! Run 0 holds what happened between scripts.

use std::time::SystemTime;

use rusqlite::{OptionalExtension, params};

use crate::store::{from_millis, millis};
use crate::{HistoryError, HistoryStore};

/// Version 3: agent tasks and their lines.
pub(crate) const SCHEMA_V3: &str = "
CREATE TABLE agent_tasks (
    key TEXT PRIMARY KEY,
    agent TEXT NOT NULL,
    started INTEGER NOT NULL,
    ended INTEGER,
    ending TEXT
);
CREATE INDEX agent_tasks_started ON agent_tasks (started);
CREATE TABLE agent_lines (
    id INTEGER PRIMARY KEY,
    task TEXT NOT NULL REFERENCES agent_tasks (key) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    run INTEGER NOT NULL,
    tab TEXT,
    kind TEXT NOT NULL,
    text TEXT NOT NULL
);
CREATE INDEX agent_lines_task ON agent_lines (task);
";

/// The most lines a task keeps. Later ones are dropped.
pub const MAX_TASK_LINES: usize = 2_000;

/// One agent connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTask {
    /// Unique to the connection, such as its agent id.
    pub key: String,
    /// The agent's display name.
    pub agent: String,
    /// When it connected.
    pub started: SystemTime,
    /// When it ended, if it has.
    pub ended: Option<SystemTime>,
    /// How it ended, in a word, such as `gone` or `stopped`.
    pub ending: Option<String>,
}

/// One line of a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLine {
    /// When it happened.
    pub at: SystemTime,
    /// The run it belongs to, from 1, or 0 between runs.
    pub run: u32,
    /// The tab it happened in, if any.
    pub tab: Option<String>,
    /// How it shows, in a word the page understands, such as `step`.
    pub kind: String,
    /// What it says.
    pub text: String,
}

impl HistoryStore {
    /// Starts a task. Starting one again with the same key does nothing.
    pub fn start_agent_task(&self, task: &AgentTask) -> Result<(), HistoryError> {
        self.conn().execute(
            "INSERT OR IGNORE INTO agent_tasks (key, agent, started, ended, ending)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                task.key,
                task.agent,
                millis(task.started),
                task.ended.map(millis),
                task.ending
            ],
        )?;
        Ok(())
    }

    /// Marks a task ended.
    pub fn end_agent_task(
        &self,
        key: &str,
        ended: SystemTime,
        ending: &str,
    ) -> Result<(), HistoryError> {
        self.conn().execute(
            "UPDATE agent_tasks SET ended = ?2, ending = ?3 WHERE key = ?1",
            params![key, millis(ended), ending],
        )?;
        Ok(())
    }

    /// Adds a line to a task, unless it already holds [`MAX_TASK_LINES`] or is unknown.
    pub fn add_agent_line(&self, key: &str, line: &AgentLine) -> Result<(), HistoryError> {
        let conn = self.conn();
        let count: Option<i64> = conn
            .query_row(
                "SELECT (SELECT count(*) FROM agent_lines WHERE task = ?1)
                 FROM agent_tasks WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .optional()?;
        let Some(count) = count else {
            return Ok(());
        };
        if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_TASK_LINES {
            return Ok(());
        }
        conn.execute(
            "INSERT INTO agent_lines (task, at, run, tab, kind, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                key,
                millis(line.at),
                line.run,
                line.tab,
                line.kind,
                line.text
            ],
        )?;
        Ok(())
    }

    /// Tasks that started at or after `since`, newest first, at most `limit`.
    pub fn agent_tasks(
        &self,
        since: SystemTime,
        limit: usize,
    ) -> Result<Vec<AgentTask>, HistoryError> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT key, agent, started, ended, ending FROM agent_tasks
             WHERE started >= ?1 ORDER BY started DESC, rowid DESC LIMIT ?2",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![millis(since), limit], |r| {
            Ok(AgentTask {
                key: r.get(0)?,
                agent: r.get(1)?,
                started: from_millis(r.get(2)?),
                ended: r.get::<_, Option<i64>>(3)?.map(from_millis),
                ending: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// A task's lines, oldest first.
    pub fn agent_lines(&self, key: &str) -> Result<Vec<AgentLine>, HistoryError> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT at, run, tab, kind, text FROM agent_lines WHERE task = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([key], |r| {
            Ok(AgentLine {
                at: from_millis(r.get(0)?),
                run: r.get(1)?,
                tab: r.get(2)?,
                kind: r.get(3)?,
                text: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Forgets tasks that started before `before`, or every task with `None`.
    pub fn forget_agent_tasks(&self, before: Option<SystemTime>) -> Result<(), HistoryError> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        match before {
            None => {
                tx.execute("DELETE FROM agent_lines", [])?;
                tx.execute("DELETE FROM agent_tasks", [])?;
            }
            Some(before) => {
                tx.execute(
                    "DELETE FROM agent_lines WHERE task IN
                        (SELECT key FROM agent_tasks WHERE started < ?1)",
                    [millis(before)],
                )?;
                tx.execute(
                    "DELETE FROM agent_tasks WHERE started < ?1",
                    [millis(before)],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    const DAY: Duration = Duration::from_secs(86_400);

    fn task(key: &str, started: SystemTime) -> AgentTask {
        AgentTask {
            key: key.to_owned(),
            agent: "claude".to_owned(),
            started,
            ended: None,
            ending: None,
        }
    }

    fn line(run: u32, text: &str) -> AgentLine {
        AgentLine {
            at: UNIX_EPOCH + DAY,
            run,
            tab: Some("t1".to_owned()),
            kind: "step".to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn tasks_keep_their_lines_in_order() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        let start = UNIX_EPOCH + DAY;
        s.start_agent_task(&task("a", start))?;
        s.start_agent_task(&task("a", start + DAY))?;
        s.add_agent_line("a", &line(1, "went to example.com"))?;
        s.add_agent_line("a", &line(1, "clicked More"))?;
        s.add_agent_line("nobody", &line(1, "lost"))?;
        s.end_agent_task("a", start + DAY, "gone")?;
        let tasks = s.agent_tasks(UNIX_EPOCH, 10)?;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].started, start);
        assert_eq!(tasks[0].ending.as_deref(), Some("gone"));
        let text: Vec<String> = s.agent_lines("a")?.into_iter().map(|l| l.text).collect();
        assert_eq!(text, ["went to example.com", "clicked More"]);
        assert!(s.agent_lines("nobody")?.is_empty());
        Ok(())
    }

    #[test]
    fn a_task_stops_growing_at_its_cap() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        s.start_agent_task(&task("a", UNIX_EPOCH))?;
        for i in 0..MAX_TASK_LINES + 5 {
            s.add_agent_line("a", &line(1, &format!("step {i}")))?;
        }
        assert_eq!(s.agent_lines("a")?.len(), MAX_TASK_LINES);
        Ok(())
    }

    #[test]
    fn old_tasks_are_forgotten_newest_first_listed() -> Result<(), HistoryError> {
        let s = HistoryStore::in_memory()?;
        let now = UNIX_EPOCH + DAY * 100;
        s.start_agent_task(&task("old", now - DAY * 40))?;
        s.add_agent_line("old", &line(1, "old"))?;
        s.start_agent_task(&task("mid", now - DAY * 2))?;
        s.start_agent_task(&task("new", now - DAY))?;
        s.forget_agent_tasks(Some(now - DAY * 30))?;
        let keys: Vec<String> = s
            .agent_tasks(UNIX_EPOCH, 10)?
            .into_iter()
            .map(|t| t.key)
            .collect();
        assert_eq!(keys, ["new", "mid"]);
        assert!(s.agent_lines("old")?.is_empty());
        assert_eq!(s.agent_tasks(UNIX_EPOCH, 1)?.len(), 1);
        s.forget_agent_tasks(None)?;
        assert!(s.agent_tasks(UNIX_EPOCH, 10)?.is_empty());
        Ok(())
    }
}
