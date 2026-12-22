//! `tandem-mcp setup`: adds tandem to an agent tool's MCP config.
//!
//! Every entry runs this same executable. The configs are edited by `tandem-connect`,
//! the same code behind Connect in the app.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use serde_json::json;
use tandem_connect::{Bridge, Env, SERVER_NAME};

/// Agent tools `setup` knows how to configure.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub(crate) enum Client {
    /// Claude Code's user config, for every project.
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
    let bridge = Bridge::this_command(socket)?;
    if crate::launch::enclosing_app().is_none() {
        tracing::warn!(
            command = %bridge.command().display(),
            "this tandem-mcp is not inside the tandem app. The config will point at this build"
        );
    }
    match client {
        Client::ClaudeCode => connect(tandem_connect::Client::ClaudeCode, &bridge),
        Client::ClaudeDesktop => connect(tandem_connect::Client::ClaudeDesktop, &bridge),
        Client::Cursor => connect(tandem_connect::Client::Cursor, &bridge),
        Client::Codex => connect(tandem_connect::Client::Codex, &bridge),
        Client::Print => print(&bridge),
    }
}

fn connect(client: tandem_connect::Client, bridge: &Bridge) -> anyhow::Result<()> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")?;
    let env = Env::in_shell(home);
    if !client.installed(&env) {
        tracing::warn!("{} does not look installed", client.name());
    }
    let config = client.connect(&env, bridge)?;
    tracing::info!(config = %config.display(), "added tandem. Restart {}", client.name());
    Ok(())
}

/// Prints the entry most MCP clients take.
fn print(bridge: &Bridge) -> anyhow::Result<()> {
    use std::io::Write as _;
    let entry = json!({ "command": bridge.command(), "args": bridge.args() });
    let entry = json!({ "mcpServers": { SERVER_NAME: entry } });
    let text = serde_json::to_string_pretty(&entry).context("formatting the entry")?;
    writeln!(std::io::stdout(), "{text}").context("writing to stdout")
}
