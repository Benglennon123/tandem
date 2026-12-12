//! Connects agent apps to tandem: which ones are on this Mac, which already have
//! tandem, and adding or removing tandem in their MCP configs.
//!
//! Every entry runs one command, the `tandem-mcp` bridge, with the given arguments.
//! Configs are edited in place. Other servers and settings are kept. A config that
//! does not parse is left alone and reported. `tandem-mcp setup` and the agents
//! page both use this, so there is one way to connect.

mod config;

use std::path::{Path, PathBuf};

pub use config::{
    codex_section, remove_json_entry, remove_toml_section, upsert_json_entry, upsert_toml_section,
};

/// Name of the MCP server entry in every config.
pub const SERVER_NAME: &str = "tandem";

/// What can go wrong connecting an agent app.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// A config could not be read or written.
    #[error("{action} {path}: {source}")]
    Io {
        /// What was being done, such as "reading".
        action: &'static str,
        /// The file.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// A config is not in a shape we can edit safely, so it was left alone.
    #[error("{path}: {reason}. Not changing it")]
    Unreadable {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
}

/// An agent app tandem can connect to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Client {
    /// T3 Code. It runs Claude Code and Codex, so it reads their user configs.
    T3Code,
    /// Claude Code, through `~/.claude.json`.
    ClaudeCode,
    /// The Claude desktop app's `claude_desktop_config.json`.
    ClaudeDesktop,
    /// Codex's `~/.codex/config.toml`.
    Codex,
    /// Cursor's `~/.cursor/mcp.json`.
    Cursor,
}

impl Client {
    /// Every client, recommended first.
    pub const ALL: [Self; 5] = [
        Self::T3Code,
        Self::ClaudeCode,
        Self::ClaudeDesktop,
        Self::Codex,
        Self::Cursor,
    ];

    /// The app's own name, as people know it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::T3Code => "T3 Code",
            Self::ClaudeCode => "Claude Code",
            Self::ClaudeDesktop => "Claude",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
        }
    }

    /// The configs this client reads tandem from.
    fn configs(self, env: &Env) -> Vec<Config> {
        let home = &env.home;
        let claude = Config::Json {
            path: home.join(".claude.json"),
            typed: true,
        };
        let codex = Config::Toml(home.join(".codex/config.toml"));
        match self {
            Self::T3Code => vec![claude, codex],
            Self::ClaudeCode => vec![claude],
            Self::ClaudeDesktop => vec![Config::Json {
                path: home.join("Library/Application Support/Claude/claude_desktop_config.json"),
                typed: false,
            }],
            Self::Codex => vec![codex],
            Self::Cursor => vec![Config::Json {
                path: home.join(".cursor/mcp.json"),
                typed: false,
            }],
        }
    }

    /// Signs the app is on this Mac: app bundles by name, or folders it keeps in
    /// the home folder.
    fn signs(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Self::T3Code => (&["T3 Code.app", "T3 Code (Nightly).app"], &[".t3"]),
            Self::ClaudeCode => (&[], &[".claude.json", ".claude"]),
            Self::ClaudeDesktop => (&["Claude.app"], &["Library/Application Support/Claude"]),
            Self::Codex => (&["Codex.app"], &[".codex"]),
            Self::Cursor => (&["Cursor.app"], &[".cursor"]),
        }
    }

    /// True when the app looks installed.
    #[must_use]
    pub fn installed(self, env: &Env) -> bool {
        let (apps, homes) = self.signs();
        apps.iter()
            .any(|app| env.apps.iter().any(|dir| dir.join(app).exists()))
            || homes.iter().any(|p| env.home.join(p).exists())
    }

    /// True when any config this client reads already has tandem.
    #[must_use]
    pub fn connected(self, env: &Env) -> bool {
        self.configs(env).iter().any(Config::has_tandem)
    }

    /// Adds tandem to every config this client reads, running `command` with
    /// `args`. Returns the files written. A config of an app that is not installed
    /// is skipped, unless it is the only one.
    pub fn connect(
        self,
        env: &Env,
        command: &Path,
        args: &[String],
    ) -> Result<Vec<PathBuf>, ConnectError> {
        let configs = self.configs(env);
        let only = configs.len() == 1;
        let mut written = Vec::new();
        for config in configs {
            if only || config.app_present(env) {
                config.add(command, args)?;
                written.push(config.path().to_path_buf());
            }
        }
        tracing::info!(
            client = self.name(),
            files = written.len(),
            "connected tandem"
        );
        Ok(written)
    }

    /// Removes tandem from every config this client reads. Returns the files
    /// changed.
    pub fn disconnect(self, env: &Env) -> Result<Vec<PathBuf>, ConnectError> {
        let mut changed = Vec::new();
        for config in self.configs(env) {
            if config.remove()? {
                changed.push(config.path().to_path_buf());
            }
        }
        tracing::info!(
            client = self.name(),
            files = changed.len(),
            "disconnected tandem"
        );
        Ok(changed)
    }
}

/// Where to look: the home folder, and the folders that hold apps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Env {
    /// The human's home folder.
    pub home: PathBuf,
    /// Folders that hold app bundles.
    pub apps: Vec<PathBuf>,
}

impl Env {
    /// This Mac's: `$HOME`, `/Applications` and `~/Applications`. `None` without a
    /// home.
    #[must_use]
    pub fn current() -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        Some(Self {
            apps: vec![PathBuf::from("/Applications"), home.join("Applications")],
            home,
        })
    }
}

/// One config file.
#[derive(Debug, Clone)]
enum Config {
    /// A JSON file with `mcpServers`. `typed` adds `"type": "stdio"`, as Claude
    /// Code writes it.
    Json { path: PathBuf, typed: bool },
    /// Codex's TOML file with `[mcp_servers.*]` tables.
    Toml(PathBuf),
}

impl Config {
    fn path(&self) -> &Path {
        match self {
            Self::Json { path, .. } | Self::Toml(path) => path,
        }
    }

    /// True when the folder the file lives in exists, so its app is set up.
    fn app_present(&self, env: &Env) -> bool {
        let path = self.path();
        // `~/.claude.json` sits in the home folder itself, so ask for the file.
        if path.parent() == Some(env.home.as_path()) {
            return path.exists();
        }
        path.parent().is_some_and(Path::exists)
    }

    fn has_tandem(&self) -> bool {
        let Ok(text) = std::fs::read_to_string(self.path()) else {
            return false;
        };
        match self {
            Self::Json { .. } => serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .is_some_and(|v| v["mcpServers"][SERVER_NAME].is_object()),
            Self::Toml(_) => text
                .lines()
                .any(|l| l.trim() == format!("[mcp_servers.{SERVER_NAME}]")),
        }
    }

    fn add(&self, command: &Path, args: &[String]) -> Result<(), ConnectError> {
        let command = command.display().to_string();
        let text = read_or_empty(self.path())?;
        let updated = match self {
            Self::Json { path, typed } => {
                let mut entry = serde_json::json!({ "command": command, "args": args });
                if *typed {
                    entry["type"] = "stdio".into();
                }
                upsert_json_entry(&text, entry).map_err(|reason| ConnectError::Unreadable {
                    path: path.clone(),
                    reason,
                })?
            }
            Self::Toml(_) => upsert_toml_section(&text, &codex_section(&command, args)),
        };
        write_atomic(self.path(), &updated)
    }

    /// Removes tandem. False when it was not there.
    fn remove(&self) -> Result<bool, ConnectError> {
        let text = read_or_empty(self.path())?;
        let updated = match self {
            Self::Json { path, .. } => {
                remove_json_entry(&text).map_err(|reason| ConnectError::Unreadable {
                    path: path.clone(),
                    reason,
                })?
            }
            Self::Toml(_) => remove_toml_section(&text),
        };
        match updated {
            Some(updated) => write_atomic(self.path(), &updated).map(|()| true),
            None => Ok(false),
        }
    }
}

fn read_or_empty(path: &Path) -> Result<String, ConnectError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(ConnectError::Io {
            action: "reading",
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Writes through a temp file and a rename, so a crash never leaves half a config.
fn write_atomic(path: &Path, text: &str) -> Result<(), ConnectError> {
    let io = |action, path: &Path| {
        let path = path.to_path_buf();
        move |source| ConnectError::Io {
            action,
            path,
            source,
        }
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io("creating", dir))?;
    }
    let tmp = path.with_extension("tandem-tmp");
    std::fs::write(&tmp, text).map_err(io("writing", &tmp))?;
    std::fs::rename(&tmp, path).map_err(io("replacing", path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(dir: &Path) -> Env {
        Env {
            home: dir.join("home"),
            apps: vec![dir.join("Applications")],
        }
    }

    #[test]
    fn nothing_is_installed_in_an_empty_home() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        for client in Client::ALL {
            assert!(!client.installed(&env), "{client:?}");
            assert!(!client.connected(&env), "{client:?}");
        }
    }

    #[test]
    fn apps_are_found_by_bundle_or_home_folder() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        std::fs::create_dir_all(env.apps[0].join("T3 Code (Nightly).app")).unwrap();
        std::fs::create_dir_all(env.home.join(".codex")).unwrap();
        assert!(Client::T3Code.installed(&env));
        assert!(Client::Codex.installed(&env));
        assert!(!Client::Cursor.installed(&env));
    }

    #[test]
    fn t3_code_writes_claude_and_codex_when_both_are_set_up() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        std::fs::create_dir_all(env.home.join(".codex")).unwrap();
        std::fs::write(env.home.join(".claude.json"), r#"{"numStartups":3}"#).unwrap();
        let written = Client::T3Code
            .connect(&env, Path::new("/a/tandem-mcp"), &[])
            .unwrap();
        assert_eq!(written.len(), 2);
        let claude: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(env.home.join(".claude.json")).unwrap())
                .unwrap();
        assert_eq!(claude["numStartups"], 3);
        assert_eq!(claude["mcpServers"]["tandem"]["type"], "stdio");
        assert_eq!(claude["mcpServers"]["tandem"]["command"], "/a/tandem-mcp");
        assert!(Client::Codex.connected(&env));
        assert!(Client::ClaudeCode.connected(&env));
    }

    #[test]
    fn t3_code_skips_codex_when_codex_is_not_set_up() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        std::fs::create_dir_all(&env.home).unwrap();
        std::fs::write(env.home.join(".claude.json"), "{}").unwrap();
        let written = Client::T3Code.connect(&env, Path::new("/a"), &[]).unwrap();
        assert_eq!(written, vec![env.home.join(".claude.json")]);
        assert!(!env.home.join(".codex").exists());
    }

    #[test]
    fn a_single_config_is_written_even_before_the_app_made_it() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        Client::Cursor.connect(&env, Path::new("/a"), &[]).unwrap();
        assert!(Client::Cursor.connected(&env));
    }

    #[test]
    fn disconnect_removes_tandem_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        let path = env.home.join(".cursor/mcp.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"mcpServers":{"other":{"command":"x"}}}"#).unwrap();
        Client::Cursor.connect(&env, Path::new("/a"), &[]).unwrap();
        assert_eq!(Client::Cursor.disconnect(&env).unwrap(), vec![path.clone()]);
        assert!(!Client::Cursor.connected(&env));
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert!(Client::Cursor.disconnect(&env).unwrap().is_empty());
    }

    #[test]
    fn a_broken_config_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        let path = env.home.join(".cursor/mcp.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{not json").unwrap();
        assert!(matches!(
            Client::Cursor.connect(&env, Path::new("/a"), &[]),
            Err(ConnectError::Unreadable { .. })
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not json");
    }

    #[test]
    fn atomic_write_creates_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/mcp.json");
        write_atomic(&path, "{}\n").unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{}\n");
    }
}
