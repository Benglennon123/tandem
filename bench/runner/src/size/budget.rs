//! The size check's scripts and their byte budgets, kept in `size/` in this crate.
//!
//! Each script is a `.js` file whose first line names its task, `// task: chore-bulk`.
//! A second line `// approvals: on` runs it on an app that asks before it acts.
//! `budgets.toml` maps each script's name to the bytes its result may have. A result
//! may grow past its budget by [`margin`] before the check fails. One that shrinks is
//! shown, so the budget can be lowered.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::error::AgentbenchError;

/// The budget file's name inside the scripts' folder.
pub const FILE: &str = "budgets.toml";

/// The smallest growth the check lets pass, in bytes.
const MIN_MARGIN: usize = 16;
/// The growth the check lets pass, in percent of the budget.
const MARGIN_PERCENT: usize = 2;

/// One size script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// The file name without `.js`.
    pub name: String,
    /// The task whose start page the script gets as `params.url`.
    pub task: String,
    /// Whether it runs with approvals on, from a second line `// approvals: on`. It then
    /// fails if it stops to ask the human.
    pub approvals: bool,
    /// The script.
    pub code: String,
}

/// How one result compares with its budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// No budget yet.
    New,
    /// The same bytes as the budget.
    Same,
    /// Grown, but within the margin.
    Within(usize),
    /// Smaller than the budget, so the budget can come down.
    Shrank(usize),
    /// Grown past the margin. The check fails.
    Grew(usize),
}

impl Verdict {
    /// Whether this fails the check.
    pub fn fails(self) -> bool {
        matches!(self, Self::Grew(_) | Self::New)
    }
}

/// The scripts in `dir`, by name.
pub fn scripts(dir: &Path) -> Result<Vec<Script>, AgentbenchError> {
    let io = |path: &Path, source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    };
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| io(dir, e))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "js"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let code = std::fs::read_to_string(&path).map_err(|e| io(&path, e))?;
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            let task = code
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("// task:"))
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .ok_or_else(|| AgentbenchError::Invalid {
                    path: path.clone(),
                    reason: "the first line must be `// task: <id>`".to_owned(),
                })?;
            let approvals = code.lines().nth(1) == Some("// approvals: on");
            Ok(Script {
                name,
                task,
                approvals,
                code,
            })
        })
        .collect()
}

/// Reads `budgets.toml`: script name to bytes. A missing file is no budgets.
pub fn read(path: &Path) -> Result<BTreeMap<String, usize>, AgentbenchError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(source) => {
            return Err(AgentbenchError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    toml::from_str(&text).map_err(|source| AgentbenchError::Parse {
        path: path.to_owned(),
        source: Box::new(source),
    })
}

/// The budget file for these results, with its header.
pub fn render(measured: &BTreeMap<String, usize>) -> String {
    let mut out = String::from(
        "# Result bytes per size script, from `just bench-size --update`. The check fails\n\
         # when a result grows past its budget by more than 2% (at least 16 bytes).\n\
         # Lower a budget when a change makes a result smaller. Raise one only when the\n\
         # growth is meant. See bench/docs/methodology.md.\n\n",
    );
    for (name, bytes) in measured {
        let _ = writeln!(out, "{name} = {bytes}");
    }
    out
}

/// How much a result may grow past `budget` and still pass.
pub fn margin(budget: usize) -> usize {
    (budget * MARGIN_PERCENT / 100).max(MIN_MARGIN)
}

/// Compares one result with its budget.
pub fn verdict(bytes: usize, budget: Option<usize>) -> Verdict {
    match budget {
        None => Verdict::New,
        Some(b) if bytes == b => Verdict::Same,
        Some(b) if bytes < b => Verdict::Shrank(b),
        Some(b) if bytes <= b + margin(b) => Verdict::Within(b),
        Some(b) => Verdict::Grew(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_past_the_margin_fails_and_shrinking_shows() {
        assert_eq!(verdict(1000, Some(1000)), Verdict::Same);
        assert_eq!(verdict(1020, Some(1000)), Verdict::Within(1000));
        assert_eq!(verdict(1021, Some(1000)), Verdict::Grew(1000));
        assert_eq!(verdict(10_200, Some(10_000)), Verdict::Within(10_000));
        assert_eq!(verdict(10_201, Some(10_000)), Verdict::Grew(10_000));
        assert_eq!(verdict(316, Some(300)), Verdict::Within(300));
        assert_eq!(verdict(317, Some(300)), Verdict::Grew(300));
        assert_eq!(verdict(900, Some(1000)), Verdict::Shrank(1000));
        assert!(verdict(5, None).fails());
        assert!(!verdict(900, Some(1000)).fails());
    }

    #[test]
    fn budgets_round_trip_through_the_file() {
        let measured = BTreeMap::from([("a".to_owned(), 12), ("b-c".to_owned(), 3400)]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, render(&measured)).unwrap();
        assert_eq!(read(&path).unwrap(), measured);
        assert!(read(&dir.path().join("none.toml")).unwrap().is_empty());
    }

    #[test]
    fn the_kept_scripts_name_known_tasks_and_have_budgets() {
        let dir = crate::bench_dir().join("size");
        let tasks = crate::task::load_dir(&crate::bench_dir().join("tasks")).unwrap();
        let budgets = read(&dir.join(FILE)).unwrap();
        let scripts = scripts(&dir).unwrap();
        assert!(scripts.len() >= 6);
        for s in &scripts {
            assert!(
                tasks.iter().any(|t| t.id == s.task),
                "{}: no task {}",
                s.name,
                s.task
            );
            assert!(budgets.contains_key(&s.name), "{} has no budget", s.name);
        }
        assert!(
            scripts.iter().any(|s| s.approvals),
            "no script checks that reading does not ask"
        );
        for name in budgets.keys() {
            assert!(
                scripts.iter().any(|s| &s.name == name),
                "budget for no script {name}"
            );
        }
    }
}
