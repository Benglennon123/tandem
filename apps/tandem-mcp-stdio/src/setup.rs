//! `tandem-mcp setup`: adds tandem to an agent tool's MCP config.
//!
//! Every entry runs this same executable. The configs and how they are edited are
//! `tandem-connect`, which the agents page uses too.

use std::path::Path;

use anyhow::Context as _;
use serde_json::json;
use tandem_connect::{Client as App, Env, SERVER_NAME};

/// Agent tools `setup` knows how to configure.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub(crate) enum Client {
    /// T3 Code, through the Claude Code and Codex configs it reads.
    T3Code,
    /// Claude Code's `~/.claude.json`, for every project.
    ClaudeCode,
    /// Claude Desktop's `claude_desktop_config.json`.
    ClaudeDesktop,
    /// Cursor's `~/.cursor/mcp.json`.
    Cursor,
    /// Codex's `~/.codex/config.toml`.
    Codex,
    /// Print a generic `mcpServers` entry to stdout for any other tool.
    Print,
}

/// Configures `client` to run this executable as its tandem MCP server.
pub(crate) fn run(client: Client, socket: Option<&Path>) -> anyhow::Result<()> {
    let command = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .context("finding this executable")?;
    if crate::launch::enclosing_app().is_none() {
        tracing::warn!(
            command = %command.display(),
            "this tandem-mcp is not inside the tandem app. The config will point at this build"
        );
    }
    let args: Vec<String> = socket
        .map(|s| vec!["--socket".to_owned(), s.display().to_string()])
        .unwrap_or_default();
    let app = match client {
        Client::T3Code => App::T3Code,
        Client::ClaudeCode => App::ClaudeCode,
        Client::ClaudeDesktop => App::ClaudeDesktop,
        Client::Cursor => App::Cursor,
        Client::Codex => App::Codex,
        Client::Print => {
            let entry =
                json!({ "mcpServers": { SERVER_NAME: { "command": command, "args": args } } });
            let text = serde_json::to_string_pretty(&entry).context("formatting the entry")?;
            use std::io::Write as _;
            return writeln!(std::io::stdout(), "{text}").context("writing to stdout");
        }
    };
    let env = Env::current().context("HOME is not set")?;
    let written = app
        .connect(&env, &command, &args)
        .with_context(|| format!("connecting {}", app.name()))?;
    for path in &written {
        tracing::info!(config = %path.display(), "added tandem");
    }
    tracing::info!("restart {} to pick it up", app.name());
    Ok(())
}
