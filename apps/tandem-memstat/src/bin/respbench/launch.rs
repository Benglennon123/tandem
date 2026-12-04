//! Starts a browser through Launch Services without activating it, as `open -g`
//! does, and quits it with SIGTERM, the way Cmd+Q does.
//!
//! The window still shows, so its pages paint, but the app the human is using keeps
//! the keyboard. Launch Services gives the app a clean environment, so every
//! variable goes by `--env`. `scripts/dev/launch-test.sh` launches tandem the same way.

use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};

/// How long the browser's process gets to appear, and to quit.
const WAIT: Duration = Duration::from_secs(30);

/// Starts `app` with `env` and `args`, writing its output to `log`. Returns the pid
/// of its main process.
pub(crate) fn start(
    app: &Path,
    env: &[String],
    args: &[String],
    log: &Path,
) -> anyhow::Result<i32> {
    let name = executable_name(app)?;
    let before: HashSet<i32> = running(&name)?.into_iter().collect();
    let log = log.display().to_string();
    let mut open: Vec<String> = vec!["-g".into(), "-n".into(), "-a".into()];
    open.push(app.display().to_string());
    open.extend(["--stdout".into(), log.clone(), "--stderr".into(), log]);
    for var in env {
        open.extend(["--env".into(), var.clone()]);
    }
    if !args.is_empty() {
        open.push("--args".into());
        open.extend(args.iter().cloned());
    }
    let status = Command::new("open")
        .args(&open)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("running open")?;
    if !status.success() {
        bail!("open failed with {status}");
    }
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(pid) = running(&name)?.into_iter().find(|p| !before.contains(p)) {
            return Ok(pid);
        }
        if Instant::now() >= deadline {
            bail!("{name} did not start");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Sends SIGTERM to `pid` and waits for it to exit.
pub(crate) fn quit(pid: i32) -> anyhow::Result<()> {
    let status = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .context("running kill")?;
    if !status.success() {
        bail!("kill -TERM {pid} failed");
    }
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !alive {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    bail!("{pid} did not quit")
}

/// The bundle's main executable, as its process is named.
fn executable_name(app: &Path) -> anyhow::Result<String> {
    let output = Command::new("defaults")
        .args([
            "read",
            &app.join("Contents/Info").display().to_string(),
            "CFBundleExecutable",
        ])
        .output()
        .context("reading the bundle's executable")?;
    let name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if name.is_empty() {
        bail!("{} has no CFBundleExecutable", app.display());
    }
    Ok(name)
}

/// Pids of processes named exactly `name`.
fn running(name: &str) -> anyhow::Result<Vec<i32>> {
    let output = Command::new("pgrep")
        .args(["-x", name])
        .output()
        .context("running pgrep")?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect())
}
