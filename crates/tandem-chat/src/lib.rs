//! Chat with an agent in its panel: runs the human's own agent CLI, headless, with
//! only tandem's tools, and reads what it says. See ADR 0081.
//!
//! `command` builds the command line and the words the agent starts with.
//! `stream` turns each line the CLI writes into an [`Event`]. It is pure and
//! tested. `session` starts the process, sends the human's messages and hands
//! each event to a callback, from a thread of its own.

mod command;
mod session;
mod stream;

pub use command::{Here, Runner, find_claude};
pub use session::Session;
pub use stream::{Event, parse_line, user_line};

/// What can go wrong running a chat.
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    /// The agent's command could not be started.
    #[error("couldn't start {program}: {source}")]
    Start {
        /// The program.
        program: String,
        /// Why.
        source: std::io::Error,
    },
    /// A message could not be sent, because the agent stopped.
    #[error("the agent stopped")]
    Stopped,
    /// The chat's folder could not be made.
    #[error("couldn't make {path}: {source}")]
    Folder {
        /// The folder.
        path: std::path::PathBuf,
        /// Why.
        source: std::io::Error,
    },
}
