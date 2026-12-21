//! Connects agent apps to tandem: which are on this Mac, whether each one's MCP
//! config runs this tandem, and pointing it here.
//!
//! `tandem-mcp setup`, the welcome and the agents page all use this, so there is one
//! way to connect. Only tandem's own entry in a config changes. The rest of the file
//! stays as it is, byte for byte in JSON. A config that does not parse is left alone and
//! reported. Nothing is written except by [`Client::connect`].
//!
//! - `client`: the agent apps, and their state.
//! - `bridge`: the `tandem-mcp` command an agent runs, and whether it will stay put.
//! - `json` and `toml`: tandem's entry in each kind of config, string in, string out.
//! - `file`: reading a config and replacing it safely.

mod bridge;
mod client;
mod file;
mod json;
mod toml;

use std::path::PathBuf;

pub use bridge::{Bridge, BridgeProblem};
pub use client::{Client, Env, Status};

/// Name of tandem's MCP server entry in every config.
pub const SERVER_NAME: &str = "tandem";

/// What can go wrong connecting an agent app.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// This tandem has no command an agent could keep running.
    #[error(transparent)]
    Bridge(#[from] BridgeProblem),
    /// A config could not be read or written.
    #[error("{action} {path}: {source}")]
    Io {
        /// What was being done, such as "reading".
        action: &'static str,
        /// The config.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// A config is not in a shape we can edit safely, so it was left alone.
    #[error("{path} was left alone: {reason}")]
    Unreadable {
        /// The config.
        path: PathBuf,
        /// What is wrong with it, such as "it is not valid JSON".
        reason: String,
    },
    /// Another app kept changing the config, or the entry was not there afterwards.
    #[error("{path} changed while tandem was writing to it. Try again")]
    NotKept {
        /// The config.
        path: PathBuf,
    },
}

/// What connecting needs to know: where agent apps are, and the command to give them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// Where agent apps and their configs are.
    pub env: Env,
    /// This tandem's command, or why it has none to give.
    pub bridge: Result<Bridge, BridgeProblem>,
}

/// tandem's entry as a config has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    /// The command it runs. Empty when it has none.
    command: String,
    /// The command's arguments.
    args: Vec<String>,
    /// False when the config turns it off.
    enabled: bool,
}
