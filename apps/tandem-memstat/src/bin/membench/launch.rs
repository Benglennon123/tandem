//! Starts a browser through Launch Services without activating it, as `open -g`
//! does, and finds the process it started.
//!
//! The window still shows, so its pages are on screen and paint, but the app the
//! human is using keeps the keyboard. Launch Services starts the app with a clean
//! environment, so every variable goes by `--env`. See `scripts/dev/launch-test.sh`,
//! which launches tandem the same way.

use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};

use crate::browser::{Browser, Launch};

/// How long the browser's process gets to appear after `open` returns.
const APPEAR_WAIT: Duration = Duration::from_secs(15);

/// Starts `browser` with `launch`, writing its output to `log`, and returns the
/// pid of its main process.
pub(crate) fn start(browser: &Browser, launch: &Launch, log: &Path) -> anyhow::Result<i32> {
    let name = browser.process_name()?;
    let before: HashSet<i32> = running(&name)?.into_iter().collect();
    let status = Command::new("open")
        .args(open_args(&browser.app, launch, log))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("running open")?;
    if !status.success() {
        bail!("open failed with {status}");
    }
    let deadline = Instant::now() + APPEAR_WAIT;
    loop {
        if let Some(pid) = running(&name)?.into_iter().find(|p| !before.contains(p)) {
            return Ok(pid);
        }
        if Instant::now() >= deadline {
            bail!("{name} did not start{}", log_tail(log));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The arguments to `open`: a new instance, in the background, with its output
/// in `log`.
fn open_args(app: &Path, launch: &Launch, log: &Path) -> Vec<String> {
    let log = log.display().to_string();
    let mut args: Vec<String> = vec!["-g".into(), "-n".into(), "-a".into()];
    args.push(app.display().to_string());
    args.extend(["--stdout".into(), log.clone(), "--stderr".into(), log]);
    for var in &launch.env {
        args.extend(["--env".into(), var.clone()]);
    }
    if !launch.args.is_empty() {
        args.push("--args".into());
        args.extend(launch.args.iter().cloned());
    }
    args
}

/// Whether `pid` is still running as `name`.
pub(crate) fn alive(pid: i32, name: &str) -> bool {
    tandem_memory::processes().is_ok_and(|all| all.iter().any(|p| p.pid == pid && p.name == name))
}

/// Main processes named `name`, those launchd started. Helpers have the browser
/// as their parent, so they never count.
fn running(name: &str) -> anyhow::Result<Vec<i32>> {
    let all = tandem_memory::processes().context("listing processes")?;
    Ok(all
        .into_iter()
        .filter(|p| p.name == name && p.parent == 1)
        .map(|p| p.pid)
        .collect())
}

/// The last lines of the browser's log, to explain a failure. Empty without one.
pub(crate) fn log_tail(log: &Path) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    if tail.trim().is_empty() {
        String::new()
    } else {
        format!(". Its log ended:\n{tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_runs_a_new_background_instance_with_its_env() {
        let launch = Launch {
            env: vec!["A=1".into(), "B=two words".into()],
            args: vec!["http://x.localhost/".into()],
        };
        let args = open_args(Path::new("/t.app"), &launch, Path::new("/l.log"));
        assert_eq!(
            args,
            [
                "-g",
                "-n",
                "-a",
                "/t.app",
                "--stdout",
                "/l.log",
                "--stderr",
                "/l.log",
                "--env",
                "A=1",
                "--env",
                "B=two words",
                "--args",
                "http://x.localhost/"
            ]
        );
    }

    #[test]
    fn no_args_means_no_args_flag() {
        let args = open_args(Path::new("/t.app"), &Launch::default(), Path::new("/l"));
        assert!(!args.contains(&"--args".to_owned()));
    }

    #[test]
    fn a_log_tail_keeps_the_last_lines() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let log = dir.path().join("l.log");
        assert_eq!(log_tail(&log), "");
        let text: String = (1..=20).map(|i| format!("line {i}\n")).collect();
        std::fs::write(&log, text)?;
        let tail = log_tail(&log);
        assert!(tail.contains("line 20") && tail.contains("line 6") && !tail.contains("line 5\n"));
        Ok(())
    }
}
