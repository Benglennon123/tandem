//! Opens tabs in Ardia through its own `ardia` command, the way its sidebar does.
//!
//! Ardia draws its own window and tabs, with Chromium inside. A tab made over
//! DevTools, or a URL given at launch, lands in Little Ardia, a small floating
//! window, not the main one a person browses in. So the benchmark drives Ardia's
//! control socket. Ardia lets in only its own signed command without asking the
//! human, so it runs that command rather than talking to the socket itself.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context as _, bail};
use serde::Deserialize;

use crate::browser::WINDOW;

/// Where Ardia's installer puts the command, under the home folder, after `PATH`.
const INSTALLED: [&str; 2] = [
    ".local/bin/ardia",
    "Library/Application Support/Ardia/CLI/current/bin/ardia",
];

/// An Ardia on a scratch data folder, ready to take tabs.
pub(super) struct Ardia {
    cli: PathBuf,
    data_dir: PathBuf,
    window: String,
    /// The main window's blank New Tab, closed once the first URL opens.
    blank: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Window {
    id: String,
    kind: String,
    #[serde(default)]
    tabs: Vec<Tab>,
}

#[derive(Debug, Deserialize)]
struct Tab {
    id: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    active: bool,
}

#[derive(Debug, Deserialize)]
struct Frame {
    frame: [f64; 4],
}

impl Ardia {
    /// Connects once Ardia lists its main window, and sizes that window as
    /// every browser's.
    pub(super) fn connect(data_dir: &Path) -> anyhow::Result<Ardia> {
        let cli = cli()?;
        let windows: Vec<Window> = serde_json::from_str(&run(&cli, data_dir, &["windows"])?)
            .context("reading Ardia's windows")?;
        let (window, blank) = main_window(windows)?;
        let ardia = Ardia {
            cli,
            data_dir: data_dir.to_path_buf(),
            window,
            blank,
        };
        ardia.size_window()?;
        Ok(ardia)
    }

    /// Opens `url` in a new tab shown in front of the main window, which stays
    /// behind the human's. The first also closes the blank New Tab Ardia starts
    /// with. Loading the first URL in that tab instead leaves it visible behind
    /// every later tab, so it keeps painting.
    pub(super) fn open(&mut self, url: &str) -> anyhow::Result<()> {
        self.run(&["tabs", "open", url, "--activate", "--window", &self.window])?;
        if let Some(tab) = self.blank.take() {
            self.run(&["tabs", "close", &tab])?;
        }
        Ok(())
    }

    /// Sets the main window to [`WINDOW`], keeping where it is. Ardia ignores
    /// `--window-size` and opens to fit the screen.
    fn size_window(&self) -> anyhow::Result<()> {
        let get = serde_json::json!({ "window": self.window }).to_string();
        let now: Frame =
            serde_json::from_str(&self.run(&["call", "windows.get", "--params", &get])?)
                .context("reading Ardia's window frame")?;
        let [x, y, ..] = now.frame;
        let set = serde_json::json!({
            "window": self.window,
            "frame": [x, y, WINDOW.0, WINDOW.1],
        })
        .to_string();
        self.run(&["call", "windows.setFrame", "--params", &set])?;
        Ok(())
    }

    fn run(&self, args: &[&str]) -> anyhow::Result<String> {
        run(&self.cli, &self.data_dir, args)
    }
}

/// The main window and its blank New Tab, if it still has one.
fn main_window(windows: Vec<Window>) -> anyhow::Result<(String, Option<String>)> {
    let Some(main) = windows.into_iter().find(|w| w.kind == "normal") else {
        bail!("Ardia has no main window yet");
    };
    let blank = main
        .tabs
        .iter()
        .find(|t| t.active && t.url.is_empty())
        .map(|t| t.id.clone());
    Ok((main.id, blank))
}

/// Runs `ardia <args> --json --data-dir <dir>` and returns what it printed.
fn run(cli: &Path, data_dir: &Path, args: &[&str]) -> anyhow::Result<String> {
    let out = Command::new(cli)
        .args(args)
        .arg("--json")
        .arg("--data-dir")
        .arg(data_dir)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("running {}", cli.display()))?;
    if !out.status.success() {
        bail!(
            "ardia {} failed: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    String::from_utf8(out.stdout).context("reading ardia's output")
}

/// Ardia's command: the first `ardia` on `PATH`, else where its installer puts it.
fn cli() -> anyhow::Result<PathBuf> {
    let on_path = std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join("ardia"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let installed = home
        .iter()
        .flat_map(|home| INSTALLED.iter().map(move |rel| home.join(rel)));
    on_path
        .into_iter()
        .chain(installed)
        .find(|p| p.is_file())
        .context(
            "Ardia's ardia command is not installed. Turn on Command Line in Ardia's \
             settings, or install it from github.com/ardia-browser/plugins releases",
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_window_and_its_blank_tab_are_found() -> anyhow::Result<()> {
        let windows: Vec<Window> = serde_json::from_str(
            r#"[
              {"id":"w-3","kind":"little","tabs":[{"id":"tab-4","url":"http://a/","active":true}]},
              {"id":"w-1","kind":"normal","focused":false,
               "tabs":[{"id":"tab-2","url":"","title":"","active":true}]}
            ]"#,
        )?;
        let (window, blank) = main_window(windows)?;
        assert_eq!((window.as_str(), blank.as_deref()), ("w-1", Some("tab-2")));
        Ok(())
    }

    #[test]
    fn a_main_window_showing_a_page_has_no_blank_tab() -> anyhow::Result<()> {
        let windows: Vec<Window> = serde_json::from_str(
            r#"[{"id":"w-1","kind":"normal","tabs":[{"id":"tab-2","url":"http://a/","active":true}]}]"#,
        )?;
        assert_eq!(main_window(windows)?.1, None);
        Ok(())
    }

    #[test]
    fn no_main_window_is_not_ready() {
        let windows: Vec<Window> = Vec::new();
        assert!(main_window(windows).is_err());
    }

    #[test]
    fn the_frame_reads_from_windows_get() -> anyhow::Result<()> {
        let frame: Frame = serde_json::from_str(
            r#"{"id":"w-1","kind":"normal","frame":[76,66,1360,860],"maximized":false}"#,
        )?;
        assert_eq!(frame.frame, [76.0, 66.0, 1360.0, 860.0]);
        Ok(())
    }
}
