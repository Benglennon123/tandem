//! The command line that runs Claude Code for a chat, and what it is told.
//!
//! The agent gets no built-in tools, so it can't read or change files or run
//! commands. Its only MCP server is tandem, through the `tandem-mcp` bridge inside
//! this app, and only tandem's two tools are allowed. It runs in a folder of its
//! own in the profile, so no project's settings or notes reach it.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;
use tandem_core::TabId;

/// tandem's tools, as Claude Code names them.
const TOOLS: [&str; 2] = ["mcp__tandem__execute", "mcp__tandem__screenshot"];

/// What the agent is told once, at the start.
const SYSTEM: &str = "You are chatting with the human in the side panel of tandem, \
     their web browser. Work in their browser with tandem's tools. Each message \
     names the tab they are looking at. To act in it, take it with \
     tandem.takeTab(id). Ask before anything that spends money, sends a message or \
     can't be undone. Answer in a few short sentences of plain text, no headings.";

/// How to run the agent for one chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runner {
    /// The `claude` program.
    pub program: PathBuf,
    /// The `tandem-mcp` bridge the agent reaches tandem through.
    pub bridge: PathBuf,
    /// The socket this tandem serves agents on, when it is not the default.
    pub socket: Option<PathBuf>,
    /// The folder the agent runs in.
    pub folder: PathBuf,
}

/// The tab the human is looking at when they send a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    /// The tab.
    pub tab: TabId,
    /// Its title.
    pub title: String,
    /// Its address.
    pub url: String,
}

impl Here {
    /// The human's message with the tab it is about, as the agent reads it.
    #[must_use]
    pub fn wrap(&self, message: &str) -> String {
        format!(
            "[The human is looking at tab {} \"{}\" {}]\n\n{message}",
            self.tab, self.title, self.url
        )
    }
}

impl Runner {
    /// The `--mcp-config` value: tandem alone.
    fn mcp_config(&self) -> String {
        let mut args = Vec::new();
        if let Some(socket) = &self.socket {
            args.push("--socket".to_owned());
            args.push(socket.display().to_string());
        }
        json!({
            "mcpServers": {
                "tandem": { "type": "stdio", "command": self.bridge.display().to_string(), "args": args }
            }
        })
        .to_string()
    }

    /// The arguments, without the program.
    #[must_use]
    pub fn args(&self) -> Vec<String> {
        let mut args: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--tools",
            "",
            "--strict-mcp-config",
            "--mcp-config",
        ]
        .map(str::to_owned)
        .to_vec();
        args.push(self.mcp_config());
        args.push("--allowedTools".to_owned());
        args.push(TOOLS.join(","));
        args.push("--append-system-prompt".to_owned());
        args.push(SYSTEM.to_owned());
        args
    }

    /// The command, ready to start in its folder.
    #[must_use]
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(self.args()).current_dir(&self.folder);
        cmd
    }
}

/// Finds the human's `claude`. An app opened from the Finder has a short `PATH`, so
/// the usual install folders are tried first, then `PATH`.
#[must_use]
pub fn find_claude(home: &Path) -> Option<PathBuf> {
    let known = [
        home.join(".local/bin/claude"),
        home.join(".claude/local/claude"),
        PathBuf::from("/opt/homebrew/bin/claude"),
        PathBuf::from("/usr/local/bin/claude"),
        home.join(".npm-global/bin/claude"),
        home.join(".bun/bin/claude"),
    ];
    let on_path = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("claude"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    known.into_iter().chain(on_path).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner(socket: Option<&str>) -> Runner {
        Runner {
            program: "/bin/claude".into(),
            bridge: "/Applications/tandem.app/Contents/MacOS/tandem-mcp".into(),
            socket: socket.map(PathBuf::from),
            folder: "/tmp/chat".into(),
        }
    }

    fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
        let i = args.iter().position(|a| a == flag).unwrap();
        &args[i + 1]
    }

    #[test]
    fn no_built_in_tools_and_only_tandem() {
        let args = runner(None).args();
        assert_eq!(after(&args, "--tools"), "");
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        assert_eq!(
            after(&args, "--allowedTools"),
            "mcp__tandem__execute,mcp__tandem__screenshot"
        );
        let mcp: serde_json::Value = serde_json::from_str(after(&args, "--mcp-config")).unwrap();
        let servers = mcp["mcpServers"].as_object().unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(
            servers["tandem"]["command"],
            "/Applications/tandem.app/Contents/MacOS/tandem-mcp"
        );
        assert_eq!(servers["tandem"]["args"], json!([]));
    }

    #[test]
    fn a_dev_socket_is_passed_to_the_bridge() {
        let args = runner(Some("/tmp/dev.sock")).args();
        let mcp: serde_json::Value = serde_json::from_str(after(&args, "--mcp-config")).unwrap();
        assert_eq!(
            mcp["mcpServers"]["tandem"]["args"],
            json!(["--socket", "/tmp/dev.sock"])
        );
    }

    #[test]
    fn json_lines_both_ways() {
        let args = runner(None).args();
        assert_eq!(after(&args, "--input-format"), "stream-json");
        assert_eq!(after(&args, "--output-format"), "stream-json");
        assert_eq!(args[0], "-p");
    }

    #[test]
    fn the_message_names_the_tab() {
        let here = Here {
            tab: TabId::new(),
            title: "Flights".into(),
            url: "https://flights.example/".into(),
        };
        let text = here.wrap("which is cheapest?");
        assert!(text.starts_with(&format!("[The human is looking at tab {}", here.tab)));
        assert!(text.ends_with("\n\nwhich is cheapest?"));
    }

    #[test]
    fn claude_is_found_in_the_home_folder() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("claude"), "").unwrap();
        assert_eq!(find_claude(dir.path()), Some(bin.join("claude")));
    }
}
