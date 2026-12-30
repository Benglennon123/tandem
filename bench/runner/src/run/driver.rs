//! The model driver: Claude Code headless, with only the harness's MCP tools.
//!
//! `claude -p --output-format stream-json` runs the agent loop, so the loop is the same
//! for every harness. Its built-in tools are all off (`--tools ""`), no settings, skills
//! or `CLAUDE.md` load, and it runs in an empty directory outside the repo with its
//! memory off. Inside the repo it would read the notes it keeps on this project, the
//! benchmark's own findings among them. Only the harness under test can reach a page.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::process::Command;

use super::transcript::Transcript;
use crate::error::AgentbenchError;

/// How long the agent and its tools may send no message before the run counts as
/// stalled, such as on a tool call that never returns.
const STALL_AFTER: Duration = Duration::from_secs(120);
/// How often the stall check runs while the driver is quiet.
const POLL: Duration = Duration::from_secs(5);

/// Keeps the driver from loading or writing the memory it keeps for each project.
const NO_MEMORY: &str = "CLAUDE_CODE_DISABLE_AUTO_MEMORY";

/// The system prompt every harness gets.
pub const SYSTEM_PROMPT: &str = "You control a web browser through the tools you have. \
Nothing else can reach a page. Work on your own until the task is done: nobody will \
answer questions. When you finish, reply with one short paragraph. If the task asks for \
a value, end with a line `answer: <value>`.";

/// How to run the driver.
#[derive(Debug, Clone)]
pub struct Driver {
    /// The `claude` executable.
    pub claude: PathBuf,
    /// The model, or the driver's default.
    pub model: Option<String>,
    /// The longest one task run may take.
    pub timeout: Duration,
}

/// One agent run's inputs.
#[derive(Debug, Clone)]
pub struct Job<'a> {
    /// The task as the agent reads it.
    pub prompt: String,
    /// The system prompt. [`SYSTEM_PROMPT`] for an agent run.
    pub system_prompt: &'a str,
    /// The MCP config file.
    pub mcp_config: &'a Path,
    /// The tool pattern to allow, such as `mcp__tandem`.
    pub allowed_tools: String,
    /// The agent's turn limit.
    pub max_turns: u32,
    /// Where to save the driver's raw output, one JSON event per line.
    pub stream_log: Option<&'a Path>,
}

impl Driver {
    /// The driver's version, for the results.
    pub async fn version(&self) -> String {
        Command::new(&self.claude)
            .arg("--version")
            .output()
            .await
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_else(|| "unknown".to_owned())
    }

    /// The arguments for one job.
    pub fn args(&self, job: &Job<'_>) -> Vec<String> {
        let mut args: Vec<String> = [
            "-p",
            &job.prompt,
            "--output-format",
            "stream-json",
            "--verbose",
            "--system-prompt",
            job.system_prompt,
            "--tools",
            "",
            "--strict-mcp-config",
            "--mcp-config",
            &job.mcp_config.display().to_string(),
            "--allowedTools",
            &job.allowed_tools,
            "--setting-sources",
            "",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--max-turns",
            &job.max_turns.to_string(),
        ]
        .map(str::to_owned)
        .to_vec();
        if let Some(model) = &self.model {
            args.extend(["--model".to_owned(), model.clone()]);
        }
        args
    }

    /// Runs one job to its end, its turn limit or the timeout. `on_tool` sees each tool
    /// call as it starts, so the runner can act alongside the agent.
    pub async fn run(
        &self,
        job: &Job<'_>,
        mut on_tool: impl FnMut(&str),
    ) -> Result<Transcript, AgentbenchError> {
        let workdir = empty_dir()?;
        let mut child = Command::new(&self.claude)
            .args(self.args(job))
            .current_dir(workdir.path())
            .env(NO_MEMORY, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|source| AgentbenchError::Io {
                path: self.claude.clone(),
                source,
            })?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AgentbenchError::Runner("the driver has no stdout".to_owned()))?;
        let mut lines = BufReader::new(stdout).lines();
        let mut log = match job.stream_log {
            Some(path) => Some(std::io::BufWriter::new(
                std::fs::File::create(path).map_err(|source| AgentbenchError::Io {
                    path: path.to_owned(),
                    source,
                })?,
            )),
            None => None,
        };
        let mut transcript = Transcript::default();
        let mut stalled = false;
        let read = async {
            let mut seen = 0;
            let mut last_progress = std::time::Instant::now();
            loop {
                match tokio::time::timeout(POLL, lines.next_line()).await {
                    Ok(Ok(Some(line))) => {
                        if let Some(log) = log.as_mut()
                            && let Err(err) = writeln!(log, "{line}")
                        {
                            tracing::warn!(%err, "cannot save the driver's stream");
                        }
                        for tool in transcript.push_line(&line) {
                            on_tool(&tool);
                        }
                    }
                    Ok(_) => break,
                    Err(_) => {}
                }
                if transcript.messages != seen {
                    seen = transcript.messages;
                    last_progress = std::time::Instant::now();
                } else if last_progress.elapsed() > STALL_AFTER {
                    stalled = true;
                    break;
                }
            }
        };
        let timed_out = tokio::time::timeout(self.timeout, read).await.is_err();
        if let Some(Err(err)) = log.as_mut().map(std::io::Write::flush) {
            tracing::warn!(%err, "cannot save the driver's stream");
        }
        if timed_out || stalled {
            let _ = child.kill().await;
            transcript.stop = Some(if timed_out { "timeout" } else { "stalled" }.to_owned());
            return Ok(transcript);
        }
        let _ = child.wait().await;
        if !transcript.finished() {
            transcript.stop = Some("driver_exited".to_owned());
        }
        Ok(transcript)
    }

    /// The driver's first-turn input with no tools: its system prompt and a short task.
    /// The task is a dozen tokens shorter than a real task's opening line.
    /// A harness's tool definitions are its runs' first-turn input less this. One call,
    /// about two thousand tokens. `None` if it fails twice.
    pub async fn baseline(&self, dir: &Path) -> Option<u64> {
        let config = dir.join("mcp.json");
        let ready = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&config, r#"{"mcpServers":{}}"#));
        if let Err(err) = ready {
            tracing::warn!(%err, "cannot set up the baseline run");
            return None;
        }
        let log = dir.join("stream.jsonl");
        let job = Job {
            system_prompt: SYSTEM_PROMPT,
            // A task it can do with no tools. Asked to open a page it cannot reach, the
            // model can think for minutes before it replies.
            prompt: "Reply with the word ok.".to_owned(),
            mcp_config: &config,
            allowed_tools: String::new(),
            max_turns: 1,
            stream_log: Some(&log),
        };
        // One call. A driver's first start can stall, so it gets a second try.
        for attempt in 1..=2 {
            match self.run(&job, |_| {}).await {
                Ok(t) => match t.turn_usage.first() {
                    Some(turn) => return Some(turn.usage.input()),
                    None => tracing::warn!(attempt, stop = ?t.stop, "baseline run gave no usage"),
                },
                Err(err) => tracing::warn!(attempt, %err, "baseline run failed"),
            }
        }
        None
    }
}

/// An empty directory outside any checkout, removed when dropped.
fn empty_dir() -> Result<tempfile::TempDir, AgentbenchError> {
    tempfile::Builder::new()
        .prefix("agentbench-cwd-")
        .tempdir()
        .map_err(|source| AgentbenchError::Io {
            path: std::env::temp_dir(),
            source,
        })
}

/// The task as the agent reads it.
pub fn prompt(goal: &str, start_url: &str) -> String {
    format!("Open {start_url} in the browser.\n\nTask: {goal}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_starts_in_an_empty_folder_outside_the_repo() {
        let dir = empty_dir().unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let inside = dir.path().ancestors().any(|d| d.join(".git").exists());
        assert!(!inside, "{}", dir.path().display());
    }

    #[test]
    fn turns_off_built_in_tools_and_settings() {
        let driver = Driver {
            claude: PathBuf::from("claude"),
            model: Some("claude-opus-5-5".to_owned()),
            timeout: Duration::from_secs(1),
        };
        let job = Job {
            system_prompt: SYSTEM_PROMPT,
            prompt: prompt("Find it.", "http://127.0.0.1:1/r/x/nav/"),
            mcp_config: Path::new("/tmp/mcp.json"),
            allowed_tools: "mcp__tandem".to_owned(),
            max_turns: 10,
            stream_log: None,
        };
        let args = driver.args(&job);
        let after = |flag: &str| {
            let at = args.iter().position(|a| a == flag).unwrap_or(usize::MAX);
            args.get(at + 1).cloned()
        };
        assert_eq!(after("--tools").as_deref(), Some(""));
        assert_eq!(after("--setting-sources").as_deref(), Some(""));
        assert_eq!(after("--max-turns").as_deref(), Some("10"));
        assert_eq!(after("--model").as_deref(), Some("claude-opus-5-5"));
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        assert!(job.prompt.starts_with("Open http://127.0.0.1:1/r/x/nav/"));
    }
}
