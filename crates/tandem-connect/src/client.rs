//! The agent apps tandem connects to: how to tell each is on this Mac, where it keeps
//! its MCP servers, and whether it runs this tandem.

use std::path::{Path, PathBuf};

use super::{Bridge, ConnectError, Entry, file, json, toml};

/// An agent app tandem can connect to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Client {
    /// Claude Code, through the user config `claude mcp add --scope user` writes.
    ClaudeCode,
    /// Claude Desktop's `claude_desktop_config.json`.
    ClaudeDesktop,
    /// Cursor's `~/.cursor/mcp.json`.
    Cursor,
    /// Codex's `~/.codex/config.toml`.
    Codex,
}

/// Where an agent app stands with this tandem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The app is not on this Mac.
    NotInstalled,
    /// Its config has no tandem, or has it turned off.
    NotConnected,
    /// Its config runs this tandem.
    Connected,
    /// Its config runs another copy of tandem, one that is still there.
    OtherCopy,
    /// Its config names a tandem that is no longer there, as after the app moved.
    Moved,
}

/// Where agent apps and their configs are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Env {
    /// Folders that hold app bundles.
    pub apps: Vec<PathBuf>,
    /// The human's home folder.
    pub home: PathBuf,
    /// The folder that holds Claude Code's `.claude.json`.
    pub claude: PathBuf,
    /// Codex's folder.
    pub codex: PathBuf,
}

impl Env {
    /// The usual places under `home`.
    #[must_use]
    pub fn new(home: PathBuf) -> Self {
        Self {
            apps: vec![PathBuf::from("/Applications"), home.join("Applications")],
            claude: home.clone(),
            codex: home.join(".codex"),
            home,
        }
    }

    /// The same, with the folders `$CLAUDE_CONFIG_DIR` and `$CODEX_HOME` name, for a
    /// command run in the shell the agent runs in.
    #[must_use]
    pub fn in_shell(home: PathBuf) -> Self {
        let named = |key| std::env::var_os(key).filter(|v| !v.is_empty());
        let mut env = Self::new(home);
        if let Some(dir) = named("CLAUDE_CONFIG_DIR") {
            env.claude = dir.into();
        }
        if let Some(dir) = named("CODEX_HOME") {
            env.codex = dir.into();
        }
        env
    }
}

impl Client {
    /// Every client, in the order they are listed.
    pub const ALL: [Self; 4] = [
        Self::ClaudeCode,
        Self::ClaudeDesktop,
        Self::Cursor,
        Self::Codex,
    ];

    /// The app's own name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Cursor => "Cursor",
            Self::Codex => "Codex",
        }
    }

    /// The config that holds its MCP servers.
    #[must_use]
    pub fn config(self, env: &Env) -> PathBuf {
        match self {
            Self::ClaudeCode => env.claude.join(".claude.json"),
            Self::ClaudeDesktop => env.home.join(if cfg!(target_os = "macos") {
                "Library/Application Support/Claude/claude_desktop_config.json"
            } else {
                ".config/Claude/claude_desktop_config.json"
            }),
            Self::Cursor => env.home.join(".cursor/mcp.json"),
            Self::Codex => env.codex.join("config.toml"),
        }
    }

    /// True when the app is on this Mac. A desktop app is there when its bundle is. A
    /// command line one can sit anywhere, so it is there once it has run and left its
    /// own files.
    #[must_use]
    pub fn installed(self, env: &Env) -> bool {
        let app = |name: &str| env.apps.iter().any(|dir| dir.join(name).exists());
        match self {
            Self::ClaudeCode => self.config(env).exists(),
            Self::ClaudeDesktop => app("Claude.app"),
            Self::Cursor => app("Cursor.app"),
            Self::Codex => env.codex.exists() || app("Codex.app"),
        }
    }

    /// Where the app stands now, read from its config. `bridge` is this tandem's
    /// command, if it has one.
    pub fn status(self, env: &Env, bridge: Option<&Bridge>) -> Result<Status, ConnectError> {
        if !self.installed(env) {
            return Ok(Status::NotInstalled);
        }
        Ok(match self.entry(env)? {
            None => Status::NotConnected,
            Some(entry) if !entry.enabled => Status::NotConnected,
            Some(entry) if bridge.is_some_and(|b| runs(&entry, b)) => Status::Connected,
            Some(entry) if Path::new(&entry.command).is_file() => Status::OtherCopy,
            Some(_) => Status::Moved,
        })
    }

    /// Points the app's config at `bridge`, then reads it back to check it is there.
    /// Returns the config's path.
    pub fn connect(self, env: &Env, bridge: &Bridge) -> Result<PathBuf, ConnectError> {
        // The app may have moved since it started.
        if !bridge.command().is_file() {
            return Err(super::BridgeProblem::Missing.into());
        }
        let path = self.config(env);
        let command = bridge.command().display().to_string();
        file::edit(&path, |config| match self {
            Self::Codex => toml::write(config, &command, bridge.args()),
            _ => json::write(config, &command, bridge.args(), self == Self::ClaudeCode),
        })?;
        match self.entry(env)? {
            Some(entry) if entry.enabled && runs(&entry, bridge) => {
                tracing::info!(client = self.name(), "connected an agent app");
                Ok(path)
            }
            _ => Err(ConnectError::NotKept { path }),
        }
    }

    /// tandem's entry in the app's config.
    fn entry(self, env: &Env) -> Result<Option<Entry>, ConnectError> {
        let path = self.config(env);
        let text = file::read(&path)?;
        match self {
            Self::Codex => toml::read(&text),
            _ => json::read(&text),
        }
        .map_err(|reason| ConnectError::Unreadable { path, reason })
    }
}

/// True when `entry` runs exactly `bridge`, and the command is there to run.
fn runs(entry: &Entry, bridge: &Bridge) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    entry.args == bridge.args()
        && real(Path::new(&entry.command)).is_some_and(|c| Some(c) == real(bridge.command()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A scratch Mac: a home, an Applications folder and a tandem in it.
    struct Mac {
        dir: tempfile::TempDir,
        env: Env,
    }

    impl Mac {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("home");
            fs::create_dir_all(&home).unwrap();
            let mut env = Env::new(home);
            env.apps = vec![dir.path().join("Applications")];
            Self { dir, env }
        }

        fn install_all(&self) {
            for app in ["Claude.app", "Cursor.app"] {
                fs::create_dir_all(self.env.apps[0].join(app)).unwrap();
            }
            fs::create_dir_all(&self.env.codex).unwrap();
            fs::write(self.env.claude.join(".claude.json"), r#"{"numStartups":3}"#).unwrap();
        }

        fn tandem(&self, at: &str) -> Bridge {
            let dir = self.dir.path().join(at).join("tandem.app/Contents/MacOS");
            fs::create_dir_all(&dir).unwrap();
            let command = dir.join("tandem-mcp");
            fs::write(&command, "").unwrap();
            Bridge::at(command, None).unwrap()
        }

        fn status(&self, client: Client, bridge: &Bridge) -> Status {
            client.status(&self.env, Some(bridge)).unwrap()
        }
    }

    #[test]
    fn nothing_is_installed_in_an_empty_home() {
        let mac = Mac::new();
        let tandem = mac.tandem("Applications");
        // What an app leaves behind does not make it installed.
        fs::create_dir_all(mac.env.home.join(".cursor")).unwrap();
        for client in Client::ALL {
            assert_eq!(mac.status(client, &tandem), Status::NotInstalled);
        }
    }

    #[test]
    fn each_app_connects_and_reads_back() {
        let mac = Mac::new();
        mac.install_all();
        let tandem = mac.tandem("Applications");
        for client in Client::ALL {
            assert_eq!(mac.status(client, &tandem), Status::NotConnected);
            let path = client.connect(&mac.env, &tandem).unwrap();
            assert!(path.starts_with(&mac.env.home));
            assert_eq!(mac.status(client, &tandem), Status::Connected);
        }
        let claude = fs::read_to_string(mac.env.home.join(".claude.json")).unwrap();
        assert!(claude.contains(r#""numStartups":3"#));
    }

    #[test]
    fn reading_never_writes() {
        let mac = Mac::new();
        mac.install_all();
        let tandem = mac.tandem("Applications");
        for client in Client::ALL {
            mac.status(client, &tandem);
        }
        assert!(!Client::Cursor.config(&mac.env).exists());
        assert!(!Client::Codex.config(&mac.env).exists());
    }

    #[test]
    fn a_moved_tandem_is_noticed_and_connects_again() {
        let mac = Mac::new();
        mac.install_all();
        let old = mac.tandem("Downloads");
        Client::Codex.connect(&mac.env, &old).unwrap();
        let new = mac.tandem("Applications");
        assert_eq!(mac.status(Client::Codex, &new), Status::OtherCopy);
        fs::remove_dir_all(mac.dir.path().join("Downloads")).unwrap();
        assert_eq!(mac.status(Client::Codex, &new), Status::Moved);
        assert!(matches!(
            Client::Codex.connect(&mac.env, &old),
            Err(ConnectError::Bridge(_))
        ));
        Client::Codex.connect(&mac.env, &new).unwrap();
        assert_eq!(mac.status(Client::Codex, &new), Status::Connected);
    }

    #[test]
    fn an_entry_for_another_socket_is_another_copy() {
        let mac = Mac::new();
        mac.install_all();
        let tandem = mac.tandem("Applications");
        Client::Cursor.connect(&mac.env, &tandem).unwrap();
        let own = Bridge::at(tandem.command().to_owned(), Some(Path::new("/s"))).unwrap();
        assert_eq!(mac.status(Client::Cursor, &own), Status::OtherCopy);
    }

    #[test]
    fn a_broken_config_is_reported_and_left_alone() {
        let mac = Mac::new();
        mac.install_all();
        let tandem = mac.tandem("Applications");
        let path = Client::ClaudeCode.config(&mac.env);
        fs::write(&path, "{broken").unwrap();
        assert!(Client::ClaudeCode.status(&mac.env, None).is_err());
        assert!(Client::ClaudeCode.connect(&mac.env, &tandem).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
    }

    #[test]
    fn a_config_that_cannot_be_written_fails() {
        use std::os::unix::fs::PermissionsExt as _;
        let mac = Mac::new();
        mac.install_all();
        let tandem = mac.tandem("Applications");
        let set = |mode| {
            fs::set_permissions(&mac.env.codex, fs::Permissions::from_mode(mode)).unwrap();
        };
        set(0o500);
        let result = Client::Codex.connect(&mac.env, &tandem);
        set(0o700);
        assert!(matches!(result, Err(ConnectError::Io { .. })));
        assert_eq!(mac.status(Client::Codex, &tandem), Status::NotConnected);
    }
}
