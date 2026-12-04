//! The SQLite file and the rule queries.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use tandem_core::site_rule::{MAX_RULE_CHARS, MAX_RULES_PER_SITE};
use tandem_core::{RuleAuthor, SiteRule};
use url::Url;

use crate::{SitePattern, SiteRulesError};

/// File name inside the profile directory.
const FILE: &str = "site-rules.sqlite";

/// Schema version, kept in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 2;

/// How long a write waits for another connection, such as the Settings pane's.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// `agent` is null for a rule the human added.
const SCHEMA: &str = "
CREATE TABLE site_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    site TEXT NOT NULL,
    text TEXT NOT NULL,
    agent TEXT,
    added_at INTEGER NOT NULL
);
CREATE INDEX site_rules_site ON site_rules (site);
";

const COLUMNS: &str = "id, site, text, agent, added_at";

/// Site rules for one profile.
///
/// Cheap to share behind an `Arc`. Each call reads the file, so several stores on
/// one profile, such as the broker's and the Settings pane's, always agree.
pub struct SiteRuleStore {
    conn: Mutex<Connection>,
}

impl std::fmt::Debug for SiteRuleStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SiteRuleStore").finish_non_exhaustive()
    }
}

impl SiteRuleStore {
    /// Opens `<profile>/site-rules.sqlite`, creating the directory and file if needed.
    ///
    /// # Errors
    /// [`SiteRulesError::Io`] or [`SiteRulesError::Sqlite`].
    pub fn open(profile: &Path) -> Result<Self, SiteRulesError> {
        std::fs::create_dir_all(profile)?;
        let conn = Connection::open(profile.join(FILE))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    /// An empty store that lives only in memory. For tests and as a fallback.
    ///
    /// # Errors
    /// [`SiteRulesError::Sqlite`].
    pub fn in_memory() -> Result<Self, SiteRulesError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self, SiteRulesError> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version == 1 {
                tx.execute_batch(
                    "ALTER TABLE site_rules RENAME TO old_site_rules;
                     DROP INDEX site_rules_site;",
                )?;
                tx.execute_batch(SCHEMA)?;
                tx.execute_batch(
                    "INSERT INTO site_rules SELECT * FROM old_site_rules;
                     DROP TABLE old_site_rules;",
                )?;
            } else if version == 0 {
                tx.execute_batch(SCHEMA)?;
            }
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every rule, by site, oldest first within a site.
    ///
    /// # Errors
    /// [`SiteRulesError::Sqlite`].
    pub fn list(&self) -> Result<Vec<SiteRule>, SiteRulesError> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM site_rules ORDER BY site, id"
        ))?;
        let rules = stmt.query_map([], rule)?.collect::<Result<_, _>>()?;
        Ok(rules)
    }

    /// The rules that apply to `url`: its host's and every wildcard over it, oldest
    /// first.
    ///
    /// # Errors
    /// [`SiteRulesError::Sqlite`].
    pub fn for_url(&self, url: &Url) -> Result<Vec<SiteRule>, SiteRulesError> {
        let Some(host) = url.host_str().filter(|h| !h.is_empty()) else {
            return Ok(Vec::new());
        };
        let mut rules: Vec<SiteRule> = self
            .list()?
            .into_iter()
            .filter(|r| SitePattern::parse(&r.site).is_ok_and(|p| p.matches_host(host)))
            .collect();
        rules.sort_by_key(|r| r.id);
        Ok(rules)
    }

    /// Adds a rule for `site`.
    ///
    /// # Errors
    /// [`SiteRulesError::Empty`], [`SiteRulesError::TooLong`], [`SiteRulesError::Full`]
    /// or [`SiteRulesError::Sqlite`].
    pub fn add(
        &self,
        site: &SitePattern,
        text: &str,
        author: RuleAuthor,
    ) -> Result<SiteRule, SiteRulesError> {
        let text = clean(text)?;
        let site = site.to_string();
        let conn = self.conn();
        let held: i64 = conn.query_row(
            "SELECT COUNT(*) FROM site_rules WHERE site = ?1",
            [&site],
            |r| r.get(0),
        )?;
        if usize::try_from(held).unwrap_or(usize::MAX) >= MAX_RULES_PER_SITE {
            return Err(SiteRulesError::Full {
                site,
                max: MAX_RULES_PER_SITE,
            });
        }
        let agent = match &author {
            RuleAuthor::Human => None,
            RuleAuthor::Agent(name) => Some(name.as_str()),
        };
        let added_at = now();
        conn.execute(
            "INSERT INTO site_rules (site, text, agent, added_at) VALUES (?1, ?2, ?3, ?4)",
            params![site, text, agent, added_at],
        )?;
        Ok(SiteRule {
            id: conn.last_insert_rowid(),
            site,
            text,
            added_by: author,
            added_at,
        })
    }

    /// Changes a rule's site and text. Who added it and when stay.
    ///
    /// # Errors
    /// [`SiteRulesError::NotFound`], the text errors of [`SiteRuleStore::add`], or
    /// [`SiteRulesError::Sqlite`].
    pub fn edit(
        &self,
        id: i64,
        site: &SitePattern,
        text: &str,
    ) -> Result<SiteRule, SiteRulesError> {
        let text = clean(text)?;
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE site_rules SET site = ?2, text = ?3 WHERE id = ?1",
            params![id, site.to_string(), text],
        )?;
        if changed == 0 {
            return Err(SiteRulesError::NotFound(id));
        }
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM site_rules WHERE id = ?1"),
            [id],
            rule,
        )
        .optional()?
        .ok_or(SiteRulesError::NotFound(id))
    }

    /// Removes an agent rule if its stored site and text still match the original.
    ///
    /// # Errors
    /// [`SiteRulesError::Sqlite`].
    pub fn remove_agent_rule(&self, original: &SiteRule) -> Result<bool, SiteRulesError> {
        let RuleAuthor::Agent(name) = &original.added_by else {
            return Ok(false);
        };
        let changed = self.conn().execute(
            "DELETE FROM site_rules WHERE id = ?1 AND site = ?2 AND text = ?3 AND agent = ?4",
            params![original.id, original.site, original.text, name],
        )?;
        Ok(changed != 0)
    }

    /// Removes a rule. Removing one that is gone does nothing.
    ///
    /// # Errors
    /// [`SiteRulesError::Sqlite`].
    pub fn remove(&self, id: i64) -> Result<(), SiteRulesError> {
        self.conn()
            .execute("DELETE FROM site_rules WHERE id = ?1", [id])?;
        Ok(())
    }
}

/// The rule as kept: trimmed, on one line, within the limit.
fn clean(text: &str) -> Result<String, SiteRulesError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(SiteRulesError::Empty);
    }
    if text.chars().count() > MAX_RULE_CHARS {
        return Err(SiteRulesError::TooLong {
            max: MAX_RULE_CHARS,
        });
    }
    Ok(text)
}

fn rule(row: &Row<'_>) -> rusqlite::Result<SiteRule> {
    let agent: Option<String> = row.get(3)?;
    Ok(SiteRule {
        id: row.get(0)?,
        site: row.get(1)?,
        text: row.get(2)?,
        added_by: agent.map_or(RuleAuthor::Human, RuleAuthor::Agent),
        added_at: row.get(4)?,
    })
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(s: &str) -> SitePattern {
        SitePattern::parse(s).unwrap()
    }

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn rules_persist_and_match_by_site() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = SiteRuleStore::open(dir.path()).unwrap();
            store
                .add(
                    &site("*.bank.example"),
                    "Never submit forms",
                    RuleAuthor::Human,
                )
                .unwrap();
            store
                .add(
                    &site("mail.bank.example"),
                    "  Ask   before\nsending ",
                    RuleAuthor::Agent("claude".into()),
                )
                .unwrap();
            store
                .add(&site("other.example"), "Fine", RuleAuthor::Human)
                .unwrap();
        }
        let store = SiteRuleStore::open(dir.path()).unwrap();
        assert_eq!(store.list().unwrap().len(), 3);
        let mail = store
            .for_url(&url("https://mail.bank.example/inbox"))
            .unwrap();
        let texts: Vec<_> = mail.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["Never submit forms", "Ask before sending"]);
        assert_eq!(mail[1].added_by, RuleAuthor::Agent("claude".into()));
        assert_eq!(
            store.for_url(&url("https://bank.example/")).unwrap().len(),
            1
        );
        assert!(
            store
                .for_url(&url("https://elsewhere.example/"))
                .unwrap()
                .is_empty()
        );
        assert!(store.for_url(&url("about:blank")).unwrap().is_empty());
    }

    #[test]
    fn text_must_be_short_and_present() {
        let store = SiteRuleStore::in_memory().unwrap();
        let s = site("a.example");
        assert!(matches!(
            store.add(&s, "  \n ", RuleAuthor::Human),
            Err(SiteRulesError::Empty)
        ));
        let long = "x".repeat(MAX_RULE_CHARS + 1);
        assert!(matches!(
            store.add(&s, &long, RuleAuthor::Human),
            Err(SiteRulesError::TooLong { .. })
        ));
        assert!(
            store
                .add(&s, &"x".repeat(MAX_RULE_CHARS), RuleAuthor::Human)
                .is_ok()
        );
    }

    #[test]
    fn a_site_holds_a_limited_number_of_rules() {
        let store = SiteRuleStore::in_memory().unwrap();
        let s = site("a.example");
        for i in 0..MAX_RULES_PER_SITE {
            store
                .add(&s, &format!("rule {i}"), RuleAuthor::Human)
                .unwrap();
        }
        assert!(matches!(
            store.add(&s, "one more", RuleAuthor::Human),
            Err(SiteRulesError::Full { .. })
        ));
        assert!(
            store
                .add(&site("b.example"), "elsewhere", RuleAuthor::Human)
                .is_ok()
        );
    }

    #[test]
    fn the_human_edits_and_removes_rules() {
        let store = SiteRuleStore::in_memory().unwrap();
        let added = store
            .add(
                &site("a.example"),
                "Old",
                RuleAuthor::Agent("claude".into()),
            )
            .unwrap();
        let edited = store.edit(added.id, &site("*.a.example"), "New").unwrap();
        assert_eq!(edited.site, "*.a.example");
        assert_eq!(edited.text, "New");
        assert_eq!(edited.added_by, added.added_by);
        assert!(matches!(
            store.edit(999, &site("a.example"), "x"),
            Err(SiteRulesError::NotFound(999))
        ));
        store.remove(added.id).unwrap();
        store.remove(added.id).unwrap();
        assert!(store.list().unwrap().is_empty());
    }
}
