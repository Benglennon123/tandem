//! Launching the tandem app in the background for one task run, and quitting it.
//!
//! Follows `scripts/launch-test.sh`: Launch Services without activating (`open -g`),
//! `TANDEM_LAUNCH_BACKGROUND=1`, and a temp profile, socket and CEF cache passed by
//! `--env`, so a run never touches the human's tandem or takes focus. The app quits
//! with SIGTERM. Its window still shows while it runs, so runs stay serial and short.

use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::error::AgentbenchError;

/// How long the app may take to answer on its socket.
const READY_WITHIN: Duration = Duration::from_secs(60);
/// How long the app may take to exit after SIGTERM.
const QUIT_WITHIN: Duration = Duration::from_secs(15);

/// A tandem app running in the background on its own temp state.
#[derive(Debug)]
pub struct App {
    pid: u32,
    dir: PathBuf,
    log: PathBuf,
}

impl App {
    /// Launches the bundle at `app` with a fresh temp profile and waits until its MCP
    /// socket answers. `env` adds variables, such as test-only settings. `recipes` is a
    /// folder of recipe files to start the profile with.
    pub fn launch(
        app: &Path,
        env: &[(String, String)],
        recipes: Option<&Path>,
    ) -> Result<Self, AgentbenchError> {
        let shell = app.join("Contents/MacOS/tandem-shell");
        if !shell.is_file() {
            return Err(fail(format!(
                "no app at {}. Build it with: just bundle-shell",
                app.display()
            )));
        }
        // A short path: a Unix socket path holds at most 104 bytes.
        let dir = PathBuf::from(format!("/tmp/tandem-bench-{}", short_id()));
        std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
        let log = dir.join("app.log");
        if let Some(recipes) = recipes {
            let to = dir.join("profile").join(tandem_recipes::store::DIR);
            super::replay::copy_dir(recipes, &to)?;
        }
        let mut vars = vec![
            ("TANDEM_PROFILE".to_owned(), path(&dir.join("profile"))),
            ("TANDEM_SOCKET".to_owned(), path(&dir.join("tandem.sock"))),
            ("TANDEM_CEF_CACHE".to_owned(), path(&dir.join("cef"))),
            ("TANDEM_LAUNCH_BACKGROUND".to_owned(), "1".to_owned()),
            ("TANDEM_TELEMETRY".to_owned(), "off".to_owned()),
            ("NO_COLOR".to_owned(), "1".to_owned()),
            ("RUST_LOG".to_owned(), "info".to_owned()),
        ];
        vars.extend_from_slice(env);

        let before = newest_pid(&shell);
        let mut open = Command::new("open");
        open.args(["-g", "-n", "-a"]).arg(app);
        open.arg("--stdout").arg(&log).arg("--stderr").arg(&log);
        for (key, value) in &vars {
            open.arg("--env").arg(format!("{key}={value}"));
        }
        let status = open.status().map_err(|e| io(Path::new("open"), e))?;
        if !status.success() {
            return Err(fail(format!("open -g failed with {status}")));
        }

        let started = Instant::now();
        let pid = loop {
            match newest_pid(&shell) {
                Some(pid) if Some(pid) != before => break pid,
                _ if started.elapsed() > Duration::from_secs(10) => {
                    return Err(fail("the app never started".to_owned()));
                }
                _ => std::thread::sleep(Duration::from_millis(250)),
            }
        };
        let app = Self { pid, dir, log };
        let socket = app.socket();
        while UnixStream::connect(&socket).is_err() {
            if !alive(pid) {
                return Err(fail(format!(
                    "the app exited early. See {}",
                    app.log.display()
                )));
            }
            if started.elapsed() > READY_WITHIN {
                return Err(fail(format!("no answer on {}", socket.display())));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        tracing::debug!(pid, ms = started.elapsed().as_millis() as u64, "app ready");
        Ok(app)
    }

    /// The app's MCP socket.
    pub fn socket(&self) -> PathBuf {
        self.dir.join("tandem.sock")
    }

    /// The app's profile.
    pub fn profile(&self) -> PathBuf {
        self.dir.join("profile")
    }

    /// The app's own log.
    pub fn log(&self) -> &Path {
        &self.log
    }

    /// Sends SIGTERM and waits for the app to exit, killing it if it does not. Copies
    /// its log to `keep_log`, then removes its temp state.
    pub fn quit(self, keep_log: Option<&Path>) -> Result<(), AgentbenchError> {
        signal("-TERM", self.pid);
        let started = Instant::now();
        let mut clean = true;
        while alive(self.pid) {
            if started.elapsed() > QUIT_WITHIN {
                signal("-KILL", self.pid);
                clean = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if let Some(to) = keep_log {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
            }
            std::fs::copy(&self.log, to).map_err(|e| io(&self.log, e))?;
        }
        std::fs::remove_dir_all(&self.dir).map_err(|e| io(&self.dir, e))?;
        if clean {
            Ok(())
        } else {
            Err(fail("the app did not quit on SIGTERM".to_owned()))
        }
    }
}

fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_owned()
}

fn path(p: &Path) -> String {
    p.display().to_string()
}

/// The newest process running exactly this executable.
fn newest_pid(shell: &Path) -> Option<u32> {
    let pattern = format!("^{}( |$)", shell.display());
    let out = Command::new("pgrep")
        .args(["-n", "-f", &pattern])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn signal(sig: &str, pid: u32) {
    let _ = Command::new("kill").args([sig, &pid.to_string()]).status();
}

fn io(path: &Path, source: std::io::Error) -> AgentbenchError {
    AgentbenchError::Io {
        path: path.to_owned(),
        source,
    }
}

fn fail(reason: String) -> AgentbenchError {
    AgentbenchError::Runner(reason)
}
