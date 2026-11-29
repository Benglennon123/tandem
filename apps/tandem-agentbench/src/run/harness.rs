//! The harnesses a suite can score, and the MCP config each one gets.
//!
//! Every harness runs under the same driver, prompt and step limit. Only the MCP config
//! differs, so a missing tool shows up as failed tasks and never as a runner special case.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

/// The pinned Playwright MCP release, so baselines stay comparable.
pub const PLAYWRIGHT_MCP: &str = "@playwright/mcp@0.0.86";

/// The pinned Chrome DevTools MCP release.
pub const CHROME_DEVTOOLS_MCP: &str = "chrome-devtools-mcp@1.14.0";

/// The pinned browser-use release, run through `uvx`.
pub const BROWSER_USE: &str = "browser-use[cli]==1.0.9";

/// Starts browser-use's MCP server on a Chromium of its own, headless, on the run's fresh
/// profile. Its CLI has no headless flag and shows a window when a display exists, and
/// `--cli-mcp` would attach to the human's Chrome. Its one argument is the profile folder.
const BROWSER_USE_LAUNCH: &str = "import sys; from browser_use.cli import _run_mcp_stdio_server as run; \
run('browser_use.mcp.cli_mcp', own_browser=True, headless=True, user_data_dir=sys.argv[1])";

/// The browser-use tools an agent may call. `browser_login` opens the human's browser and
/// `browser_feedback` writes to browser-use's team, so both stay off.
const BROWSER_USE_TOOLS: [&str; 2] = ["browser_exec", "browser_screenshot"];

/// A browser harness under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Harness {
    /// tandem: the app launched in the background, reached through `tandem-mcp`.
    Tandem,
    /// tandem with only `execute` and `screenshot`, through `TANDEM_MCP_TOOLS=code`.
    TandemCode,
    /// Playwright MCP on headless Chrome with an in-memory profile.
    Playwright,
    /// Chrome DevTools MCP on headless Chrome with a temp profile.
    ChromeDevtools,
    /// browser-use's MCP server on a headless Chromium of its own with a fresh profile.
    BrowserUse,
}

/// What a harness's MCP config needs from the run.
#[derive(Debug, Clone)]
pub struct RunEnv {
    /// The tandem app bundle.
    pub app: PathBuf,
    /// The running app's MCP socket, for tandem.
    pub socket: Option<PathBuf>,
    /// A directory the harness may write to, such as for downloads.
    pub scratch: PathBuf,
    /// The fixtures' files folder, which uploads read from.
    pub files: PathBuf,
}

impl Harness {
    /// The harness's name in results and in its MCP server key.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tandem => "tandem",
            Self::TandemCode => "tandem-code",
            Self::Playwright => "playwright",
            Self::ChromeDevtools => "chrome-devtools",
            Self::BrowserUse => "browser-use",
        }
    }

    /// Whether the harness needs the tandem app running.
    pub fn needs_app(self) -> bool {
        matches!(self, Self::Tandem | Self::TandemCode)
    }

    /// Variables the app is launched with for this harness, such as its tool profile.
    pub fn app_env(self) -> Vec<(String, String)> {
        match self {
            Self::TandemCode => vec![("TANDEM_MCP_TOOLS".to_owned(), "code".to_owned())],
            Self::Tandem | Self::Playwright | Self::ChromeDevtools | Self::BrowserUse => Vec::new(),
        }
    }

    /// Whether the runner can play the human beside this harness. The tandem tasks need
    /// it. Until a harness has one, its runs of those tasks are skipped, not failed.
    pub fn has_human_channel(self) -> bool {
        false
    }

    /// The tool pattern the driver allows: every tool of this harness's MCP server.
    pub fn allowed_tools(self) -> String {
        match self {
            Self::BrowserUse => BROWSER_USE_TOOLS
                .map(|tool| format!("mcp__{}__{tool}", self.name()))
                .join(","),
            _ => format!("mcp__{}", self.name()),
        }
    }

    /// The version that goes in the results.
    pub fn version(self, app: &Path) -> String {
        match self {
            Self::Tandem | Self::TandemCode => app_version(app),
            Self::Playwright => PLAYWRIGHT_MCP.to_owned(),
            Self::ChromeDevtools => CHROME_DEVTOOLS_MCP.to_owned(),
            Self::BrowserUse => BROWSER_USE.to_owned(),
        }
    }

    /// The `--mcp-config` JSON for one run.
    pub fn mcp_config(self, env: &RunEnv) -> Value {
        let server = match self {
            Self::Tandem | Self::TandemCode => json!({
                "command": env.app.join("Contents/MacOS/tandem-mcp"),
                "args": ["--no-launch"],
                "env": { "TANDEM_SOCKET": env.socket.clone().unwrap_or_default() },
            }),
            Self::Playwright => json!({
                "command": "npx",
                "args": [
                    "-y", PLAYWRIGHT_MCP, "--headless", "--isolated",
                    "--output-dir", env.scratch,
                    // Uploads read from the fixtures' files folder, outside any MCP root.
                    "--allow-unrestricted-file-access",
                ],
            }),
            Self::ChromeDevtools => json!({
                "command": "npx",
                "args": [
                    "-y", CHROME_DEVTOOLS_MCP, "--headless", "--isolated",
                    // Its file tools reach only these folders: uploads and its own output.
                    "--workspace", env.files, "--workspace", env.scratch,
                    // The suite is offline: no usage reports and no CrUX lookups.
                    "--no-usage-statistics", "--no-performance-crux",
                ],
            }),
            Self::BrowserUse => json!({
                "command": "uvx",
                "args": [
                    "--from", BROWSER_USE, "python", "-c", BROWSER_USE_LAUNCH,
                    env.scratch.join("profile"),
                ],
                "env": {
                    "ANONYMIZED_TELEMETRY": "false",
                    "BROWSER_USE_NO_UPDATE_CHECK": "1",
                    "BROWSER_USE_AUTO_LOGIN": "false",
                },
            }),
        };
        json!({ "mcpServers": { self.name(): server } })
    }
}

/// `CFBundleShortVersionString` and `CFBundleVersion` of the bundle, or `unknown`.
fn app_version(app: &Path) -> String {
    let plist = app.join("Contents/Info.plist");
    let read = |key: &str| {
        std::process::Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", &format!("Print {key}")])
            .arg(&plist)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    match (read("CFBundleShortVersionString"), read("CFBundleVersion")) {
        (Some(short), Some(build)) => format!("{short} ({build})"),
        (Some(short), None) => short,
        _ => "unknown".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> RunEnv {
        RunEnv {
            app: PathBuf::from("/A/tandem-shell.app"),
            socket: Some(PathBuf::from("/tmp/t/tandem.sock")),
            scratch: PathBuf::from("/tmp/t/out"),
            files: PathBuf::from("/A/files"),
        }
    }

    fn args(harness: Harness) -> Vec<Value> {
        harness.mcp_config(&env())["mcpServers"][harness.name()]["args"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn tandem_reaches_the_app_socket_without_launching() {
        let config = Harness::Tandem.mcp_config(&env());
        let server = &config["mcpServers"]["tandem"];
        assert_eq!(
            server["command"],
            "/A/tandem-shell.app/Contents/MacOS/tandem-mcp"
        );
        assert_eq!(server["args"], json!(["--no-launch"]));
        assert_eq!(server["env"]["TANDEM_SOCKET"], "/tmp/t/tandem.sock");
        assert_eq!(Harness::Tandem.allowed_tools(), "mcp__tandem");
    }

    #[test]
    fn tandem_code_is_tandem_with_the_code_profile() {
        let config = Harness::TandemCode.mcp_config(&env());
        assert_eq!(
            config["mcpServers"]["tandem-code"],
            Harness::Tandem.mcp_config(&env())["mcpServers"]["tandem"]
        );
        assert_eq!(Harness::TandemCode.allowed_tools(), "mcp__tandem-code");
        assert_eq!(
            Harness::TandemCode.app_env(),
            [("TANDEM_MCP_TOOLS".to_owned(), "code".to_owned())]
        );
        assert!(Harness::Tandem.app_env().is_empty());
    }

    #[test]
    fn playwright_is_pinned_headless_and_isolated() {
        let config = Harness::Playwright.mcp_config(&env());
        let args = config["mcpServers"]["playwright"]["args"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for want in [PLAYWRIGHT_MCP, "--headless", "--isolated"] {
            assert!(args.iter().any(|a| a == want), "{want} missing");
        }
        assert!(!Harness::Playwright.needs_app());
    }

    #[test]
    fn chrome_devtools_is_pinned_headless_isolated_and_reaches_uploads() {
        let args = args(Harness::ChromeDevtools);
        for want in [CHROME_DEVTOOLS_MCP, "--headless", "--isolated"] {
            assert!(args.iter().any(|a| a == want), "{want} missing");
        }
        let roots: Vec<_> = args
            .windows(2)
            .filter(|w| w[0] == "--workspace")
            .map(|w| w[1].clone())
            .collect();
        assert_eq!(roots, [json!("/A/files"), json!("/tmp/t/out")]);
        assert_eq!(
            Harness::ChromeDevtools.allowed_tools(),
            "mcp__chrome-devtools"
        );
        assert!(!Harness::ChromeDevtools.needs_app());
    }

    #[test]
    fn browser_use_is_pinned_headless_on_a_fresh_profile() {
        let config = Harness::BrowserUse.mcp_config(&env());
        let server = &config["mcpServers"]["browser-use"];
        assert_eq!(server["command"], "uvx");
        let args = args(Harness::BrowserUse);
        assert_eq!(args[..2], [json!("--from"), json!(BROWSER_USE)]);
        let code = args
            .iter()
            .find_map(|a| a.as_str().filter(|a| a.contains("run(")));
        let code = code.unwrap_or_default();
        assert!(code.contains("own_browser=True") && code.contains("headless=True"));
        assert_eq!(args.last(), Some(&json!("/tmp/t/out/profile")));
        assert_eq!(server["env"]["ANONYMIZED_TELEMETRY"], "false");
    }

    #[test]
    fn browser_use_allows_only_its_browser_tools() {
        assert_eq!(
            Harness::BrowserUse.allowed_tools(),
            "mcp__browser-use__browser_exec,mcp__browser-use__browser_screenshot"
        );
    }

    #[test]
    fn no_baseline_has_a_human_channel() {
        for harness in [
            Harness::Playwright,
            Harness::ChromeDevtools,
            Harness::BrowserUse,
        ] {
            assert!(!harness.has_human_channel());
        }
    }
}
