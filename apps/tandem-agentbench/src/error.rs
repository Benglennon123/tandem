//! The one error type for the benchmark's library code.

use std::path::PathBuf;

/// Errors from loading tasks, serving fixtures and running suites.
#[derive(Debug, thiserror::Error)]
pub enum AgentbenchError {
    /// A file or directory could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The path that failed.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// A task file is not valid TOML for a task.
    #[error("cannot parse {path}: {source}")]
    Parse {
        /// The task file.
        path: PathBuf,
        /// The parser's error.
        source: Box<toml::de::Error>,
    },
    /// A task file parsed but breaks a rule.
    #[error("invalid task {path}: {reason}")]
    Invalid {
        /// The task file.
        path: PathBuf,
        /// What is wrong.
        reason: String,
    },
    /// The runner could not launch, drive or quit something around the agent.
    #[error("{0}")]
    Runner(String),
    /// The server could not bind or stopped with an error.
    #[error("server error: {0}")]
    Server(#[source] std::io::Error),
}
