//! `tandem-mcp setup`: adds tandem to an agent tool's MCP config.
//!
//! Every entry runs this same executable with no arguments. Configs are edited in
//! place. Other servers and settings are kept. A config that does not parse is left
//! alone and reported.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context as _;
use serde_json::{Map, Value, json};

/// Name of the MCP server entry in every config.
const SERVER_NAME: &str = "tandem";

/// Agent tools `setup` knows how to configure.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub(crate) enum Client {
    /// Claude Code, through `claude mcp add --scope user`.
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
    let command = command.display().to_string();

    match client {
        Client::ClaudeCode => claude_code(&command, &args),
        Client::ClaudeDesktop => {
            let path = home()?.join(if cfg!(target_os = "macos") {
                "Library/Application Support/Claude/claude_desktop_config.json"
            } else {
                ".config/Claude/claude_desktop_config.json"
            });
            write_json_entry(&path, &command, &args)?;
            tracing::info!(config = %path.display(), "added tandem. Restart Claude Desktop");
            Ok(())
        }
        Client::Cursor => {
            let path = home()?.join(".cursor/mcp.json");
            write_json_entry(&path, &command, &args)?;
            tracing::info!(config = %path.display(), "added tandem to Cursor");
            Ok(())
        }
        Client::Codex => {
            let path = home()?.join(".codex/config.toml");
            let text = read_or_empty(&path)?;
            let updated = upsert_toml_section(&text, &codex_section(&command, &args));
            write_atomic(&path, &updated)?;
            tracing::info!(config = %path.display(), "added tandem to Codex");
            Ok(())
        }
        Client::Print => {
            let entry = json!({ "mcpServers": { SERVER_NAME: server_entry(&command, &args) } });
            let text = serde_json::to_string_pretty(&entry).context("formatting the entry")?;
            use std::io::Write as _;
            writeln!(std::io::stdout(), "{text}").context("writing to stdout")
        }
    }
}

fn home() -> anyhow::Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")
}

/// `{"command": ..., "args": [...]}`, the shape every JSON MCP config uses.
fn server_entry(command: &str, args: &[String]) -> Value {
    json!({ "command": command, "args": args })
}

/// Replaces any existing `claude mcp` entry named tandem with one for `command`.
fn claude_code(command: &str, args: &[String]) -> anyhow::Result<()> {
    let mut add = Command::new("claude");
    add.args(["mcp", "add", "--scope", "user", SERVER_NAME, "--", command])
        .args(args);
    // `add` refuses to overwrite, so drop an old entry first. A missing one is fine.
    let removed = Command::new("claude")
        .args(["mcp", "remove", "--scope", "user", SERVER_NAME])
        .output();
    if let Err(error) = removed {
        if error.kind() == std::io::ErrorKind::NotFound {
            anyhow::bail!(
                "the claude command was not found. Install Claude Code, or run: claude mcp add --scope user {SERVER_NAME} -- {command}"
            );
        }
        return Err(error).context("running claude mcp remove");
    }
    let output = add.output().context("running claude mcp add")?;
    anyhow::ensure!(
        output.status.success(),
        "claude mcp add failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    tracing::info!("added tandem to Claude Code for every project");
    Ok(())
}

fn read_or_empty(path: &Path) -> anyhow::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Sets `mcpServers.tandem` in the JSON config at `path`, creating it if needed.
fn write_json_entry(path: &Path, command: &str, args: &[String]) -> anyhow::Result<()> {
    let text = read_or_empty(path)?;
    let updated = upsert_json_entry(&text, server_entry(command, args))
        .with_context(|| format!("updating {}", path.display()))?;
    write_atomic(path, &updated)
}

/// Returns `config` with `mcpServers.tandem` set to `entry`. Everything else is kept.
fn upsert_json_entry(config: &str, entry: Value) -> anyhow::Result<String> {
    let mut root = if config.trim().is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_str(config).context("the config is not valid JSON. Not changing it")?
    };
    let root_map = root
        .as_object_mut()
        .context("the config is not a JSON object. Not changing it")?;
    let servers = root_map
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("mcpServers is not a JSON object. Not changing it")?;
    servers.insert(SERVER_NAME.to_owned(), entry);
    let mut out = serde_json::to_string_pretty(&root).context("formatting the config")?;
    out.push('\n');
    Ok(out)
}

/// The Codex `[mcp_servers.tandem]` table.
fn codex_section(command: &str, args: &[String]) -> String {
    // A JSON string is a valid TOML basic string.
    let quote = |s: &str| Value::String(s.to_owned()).to_string();
    let args: Vec<String> = args.iter().map(|a| quote(a)).collect();
    format!(
        "[mcp_servers.{SERVER_NAME}]\ncommand = {}\nargs = [{}]\n",
        quote(command),
        args.join(", ")
    )
}

/// Replaces the `[mcp_servers.tandem]` table in `config` with `section`, or appends it.
///
/// The table runs until the next line that starts a table.
fn upsert_toml_section(config: &str, section: &str) -> String {
    let header = format!("[mcp_servers.{SERVER_NAME}]");
    let mut out = String::new();
    let mut replaced = false;
    let mut skipping = false;
    for line in config.lines() {
        let trimmed = line.trim();
        if skipping {
            if trimmed.starts_with('[') {
                skipping = false;
            } else {
                continue;
            }
        }
        if trimmed == header {
            out.push_str(section);
            out.push('\n');
            replaced = true;
            skipping = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if !replaced {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(section);
    }
    out
}

/// Writes through a temp file and a rename, so a crash never leaves half a config.
fn write_atomic(path: &Path, text: &str) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let tmp = path.with_extension("tandem-tmp");
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_entry_is_added_and_others_kept() {
        let config = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#;
        let out = upsert_json_entry(config, server_entry("/a/tandem-mcp", &[])).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["mcpServers"]["tandem"]["command"], "/a/tandem-mcp");
    }

    #[test]
    fn json_entry_replaces_an_old_tandem() {
        let config = r#"{"mcpServers":{"tandem":{"command":"/old"}}}"#;
        let out = upsert_json_entry(config, server_entry("/new", &[])).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["mcpServers"]["tandem"]["command"], "/new");
    }

    #[test]
    fn empty_json_config_is_created() {
        let out = upsert_json_entry("", server_entry("/a", &[])).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["mcpServers"]["tandem"]["command"], "/a");
    }

    #[test]
    fn broken_json_is_not_touched() {
        assert!(upsert_json_entry("{not json", server_entry("/a", &[])).is_err());
        assert!(upsert_json_entry("[]", server_entry("/a", &[])).is_err());
    }

    #[test]
    fn toml_section_is_appended() {
        let section = codex_section("/a/tandem-mcp", &[]);
        let out = upsert_toml_section("model = \"o3\"\n", &section);
        assert_eq!(
            out,
            "model = \"o3\"\n\n[mcp_servers.tandem]\ncommand = \"/a/tandem-mcp\"\nargs = []\n"
        );
    }

    #[test]
    fn toml_section_is_replaced_in_place() {
        let config = "[mcp_servers.tandem]\ncommand = \"/old\"\nargs = []\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let section = codex_section("/new", &["--socket".into(), "/s".into()]);
        let out = upsert_toml_section(config, &section);
        assert!(out.contains("command = \"/new\"\nargs = [\"--socket\", \"/s\"]\n"));
        assert!(!out.contains("/old"));
        assert!(out.contains("[mcp_servers.other]\ncommand = \"x\"\n"));
    }

    #[test]
    fn atomic_write_creates_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/mcp.json");
        write_atomic(&path, "{}\n").unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{}\n");
    }
}
