//! Task files: one TOML file per task in `tasks/`.
//!
//! A task names a start path below the run's base, a goal for the agent, a step limit and
//! its checks. Tasks assume only a browser driven through tools, never an engine detail.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::check::Check;
use crate::error::AgentbenchError;

/// The most steps a task may allow.
pub const MAX_STEPS: u32 = 200;

/// One benchmark task.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    /// The task ID. Matches the file name.
    pub id: String,
    /// Tags for grouping results. The first is the task's area.
    pub tags: Vec<String>,
    /// The path the agent starts at, below the run's base, or an `https://` URL for a
    /// task on the live web.
    pub start: String,
    /// What the agent is told to do. `{files}` stands for the input files directory.
    pub goal: String,
    /// The most steps the agent may take.
    pub max_steps: u32,
    /// The public benchmark whose pattern the task follows, if any.
    #[serde(default)]
    pub source: Option<String>,
    /// Whether tandem runs it with approvals on, as people do. Nobody answers, so a run
    /// that asks for more than the task needs stalls. Other harnesses ignore it.
    #[serde(default)]
    pub approvals: bool,
    /// The scripted human's part, for tasks that need one.
    #[serde(default)]
    pub human: Option<Human>,
    /// The checks. All must pass.
    #[serde(deserialize_with = "one_or_many")]
    pub check: Vec<Check>,
    /// New inputs for the replay run of `--replay`. Without it the replay repeats the
    /// task as it is.
    #[serde(default)]
    pub replay: Option<Replay>,
}

/// The same task with other inputs, for the second run of a replay pair.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    /// The goal with the new inputs.
    pub goal: String,
    /// The checks for those inputs.
    #[serde(deserialize_with = "one_or_many")]
    pub check: Vec<Check>,
}

/// What the runner's scripted human does during a task.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Human {
    /// A human action to run before the agent starts, such as `login` or `open-tabs`.
    #[serde(default)]
    pub before: Option<String>,
    /// A human action to run when the agent asks for help, such as `solve-challenge`.
    #[serde(default)]
    pub on_request: Option<String>,
}

/// The human actions the fixture server knows. See `server::bench`.
pub const HUMAN_ACTIONS: &[&str] = &["login", "open-tabs", "solve-challenge"];

fn one_or_many<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<Check>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        Many(Vec<Check>),
        One(Check),
    }
    Ok(match OneOrMany::deserialize(de)? {
        OneOrMany::Many(all) => all,
        OneOrMany::One(one) => vec![one],
    })
}

impl Task {
    /// The goal with `{files}` replaced by the input files directory. `replay` picks
    /// the replay goal, when the task has one.
    pub fn render_goal(&self, files_dir: &Path, replay: bool) -> String {
        let goal = match (&self.replay, replay) {
            (Some(r), true) => &r.goal,
            _ => &self.goal,
        };
        goal.replace("{files}", &files_dir.display().to_string())
    }

    /// The checks for a run: the replay's when `replay` and the task has them.
    pub fn checks(&self, replay: bool) -> &[Check] {
        match (&self.replay, replay) {
            (Some(r), true) => &r.check,
            _ => &self.check,
        }
    }

    /// The start URL for a run, given the server's origin, such as `http://127.0.0.1:8740`.
    pub fn start_url(&self, origin: &str, run: &crate::RunId) -> String {
        if self.is_online() {
            return self.start.clone();
        }
        format!("{origin}{}{}", run.base(), self.start)
    }

    /// Whether the task starts on the live web rather than a fixture.
    pub fn is_online(&self) -> bool {
        self.start.starts_with("https://") || self.start.starts_with("http://")
    }

    fn validate(&self, path: &Path) -> Result<(), String> {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if self.id != stem {
            return Err(format!("id {:?} does not match the file name", self.id));
        }
        if !self.is_online() && (!self.start.starts_with('/') || self.start.starts_with("//")) {
            return Err("start must be a path starting with one `/`, or a URL".to_owned());
        }
        if self.tags.is_empty() {
            return Err("a task needs at least one tag".to_owned());
        }
        if self.goal.trim().is_empty() {
            return Err("the goal is empty".to_owned());
        }
        if self.max_steps == 0 || self.max_steps > MAX_STEPS {
            return Err(format!("max_steps must be 1 to {MAX_STEPS}"));
        }
        if self.check.is_empty() {
            return Err("a task needs at least one check".to_owned());
        }
        if let Some(r) = &self.replay
            && (r.goal.trim().is_empty() || r.check.is_empty())
        {
            return Err("a replay needs a goal and a check".to_owned());
        }
        if let Some(human) = &self.human {
            for action in [&human.before, &human.on_request].into_iter().flatten() {
                if !HUMAN_ACTIONS.contains(&action.as_str()) {
                    return Err(format!("unknown human action {action:?}"));
                }
            }
        }
        Ok(())
    }
}

/// Parses and checks one task file.
pub fn load_file(path: &Path) -> Result<Task, AgentbenchError> {
    let text = std::fs::read_to_string(path).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })?;
    let task: Task = toml::from_str(&text).map_err(|source| AgentbenchError::Parse {
        path: path.to_owned(),
        source: Box::new(source),
    })?;
    task.validate(path)
        .map_err(|reason| AgentbenchError::Invalid {
            path: path.to_owned(),
            reason,
        })?;
    Ok(task)
}

/// Loads every `*.toml` task in a directory, sorted by ID.
pub fn load_dir(dir: &Path) -> Result<Vec<Task>, AgentbenchError> {
    let io = |source| AgentbenchError::Io {
        path: dir.to_owned(),
        source,
    };
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(io)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();
    paths.iter().map(|path| load_file(path)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Task, String> {
        let task: Task = toml::from_str(text).map_err(|e| e.to_string())?;
        task.validate(Path::new("tasks/form-select.toml"))?;
        Ok(task)
    }

    const DOC_EXAMPLE: &str = r#"
        id = "form-select"
        tags = ["forms"]
        start = "/shop/filters"
        goal = "Show only red shirts in size M, then open the first result."
        max_steps = 15

        [check]
        kind = "server"
        expect = { color = "red", size = "M", opened = "shirt-104" }
    "#;

    #[test]
    fn a_replay_brings_its_own_goal_and_checks() {
        let text = format!(
            "{DOC_EXAMPLE}\n[replay]\ngoal = \"Show only blue shirts.\"\n[replay.check]\nkind = \"server\"\nexpect = {{ color = \"blue\" }}\n"
        );
        let task = parse(&text).unwrap();
        let files = Path::new("/f");
        assert_eq!(task.render_goal(files, true), "Show only blue shirts.");
        assert!(task.render_goal(files, false).starts_with("Show only red"));
        assert_eq!(task.checks(true).len(), 1);
        assert_ne!(task.checks(true), task.checks(false));
        let plain = parse(DOC_EXAMPLE).unwrap();
        assert_eq!(plain.checks(true), plain.checks(false));
    }

    #[test]
    fn parses_the_doc_example() {
        let task = parse(DOC_EXAMPLE).unwrap();
        assert_eq!(task.id, "form-select");
        assert_eq!(task.check.len(), 1);
        assert_eq!(task.check[0].kind(), "server");
    }

    #[test]
    fn rejects_bad_tasks() {
        assert!(parse(&DOC_EXAMPLE.replace("\"form-select\"", "\"other\"")).is_err());
        assert!(parse(&DOC_EXAMPLE.replace("\"/shop/filters\"", "\"shop\"")).is_err());
        assert!(parse(&DOC_EXAMPLE.replace("= 15", "= 0")).is_err());
        assert!(parse(&DOC_EXAMPLE.replace("[\"forms\"]", "[]")).is_err());
        assert!(parse(&format!("{DOC_EXAMPLE}\nextra = 1")).is_err());
        let human = DOC_EXAMPLE.replace("[check]", "[human]\nbefore = \"dance\"\n\n[check]");
        assert!(parse(&human).unwrap_err().contains("dance"));
    }

    #[test]
    fn renders_the_goal_and_start_url() {
        let mut task = parse(DOC_EXAMPLE).unwrap();
        task.goal = "Upload {files}/cv.txt".to_owned();
        assert_eq!(
            task.render_goal(Path::new("/in"), false),
            "Upload /in/cv.txt"
        );
        let run = crate::RunId::parse("abc").unwrap();
        assert_eq!(
            task.start_url("http://127.0.0.1:8740", &run),
            "http://127.0.0.1:8740/r/abc/shop/filters"
        );
    }

    #[test]
    fn every_task_in_the_repo_loads() {
        let tasks = load_dir(&crate::bench_dir().join("tasks")).unwrap();
        assert!(tasks.len() >= 31, "only {} tasks", tasks.len());
        assert!(
            tasks.iter().all(|t| !t.is_online()),
            "online tasks belong in tasks/online/"
        );
    }

    #[test]
    fn every_online_task_loads_and_starts_on_the_web() {
        let online = crate::bench_dir().join("tasks/online");
        for entry in std::fs::read_dir(&online).unwrap() {
            let tasks = load_dir(&entry.unwrap().path()).unwrap();
            assert!(!tasks.is_empty());
            assert!(tasks.iter().all(|t| t.is_online() && t.tags[0] == "online"));
        }
    }

    #[test]
    fn webarena_tasks_start_on_the_sites_webarena_sh_serves() {
        let dir = crate::bench_dir().join("tasks/online/webarena");
        let tasks = load_dir(&dir).unwrap();
        assert!(tasks.len() >= 25, "only {} tasks", tasks.len());
        let ports = ["8023", "7780", "9999", "7770"];
        for task in &tasks {
            let port = task
                .start
                .strip_prefix("http://localhost:")
                .unwrap_or_default();
            assert!(
                ports.iter().any(|p| port.starts_with(p)),
                "{} starts at {}",
                task.id,
                task.start
            );
            assert_eq!(task.tags[1], "webarena", "{}", task.id);
        }
    }

    #[test]
    fn an_online_start_is_used_as_it_is() {
        let task = parse(&DOC_EXAMPLE.replace("/shop/filters", "https://example.com/a")).unwrap();
        let run = crate::RunId::parse("abc").unwrap();
        assert_eq!(
            task.start_url("http://127.0.0.1:8740", &run),
            "https://example.com/a"
        );
    }
}
