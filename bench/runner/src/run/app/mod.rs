//! Launching the tandem app in the background for one task run, and quitting it.
//!
//! Follows `scripts/dev/launch-test.sh`, hidden as well: Launch Services without
//! activating and hidden (`open -g -j`), `TANDEM_LAUNCH_BACKGROUND=1`, and a temp
//! profile, socket and CEF cache passed by `--env`, so a run never touches the human's
//! tandem, takes focus or shows a window. Agent tabs draw off screen either way. The app
//! quits with SIGTERM.
//!
//! [`App`] is the only way to launch. It owns the app and its run folder from before
//! `open` runs, and quits the app and removes the folder on [`App::shutdown`] or on
//! drop: a finished run, an error, a panic, or the runner stopped by a signal.

pub mod procs;
pub mod stale;

use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::error::AgentbenchError;

/// How long the app may take to show up after `open`.
const START_WITHIN: Duration = Duration::from_secs(10);
/// How long the app may take to answer on its socket.
const READY_WITHIN: Duration = Duration::from_secs(60);
/// How often to look again while waiting.
const POLL: Duration = Duration::from_millis(250);

/// The variable that turns approvals on or off.
const APPROVALS: &str = "TANDEM_APPROVALS";

/// The variable that launches an app with approvals on, as people run it.
pub fn approvals_on() -> (String, String) {
    (APPROVALS.to_owned(), "1".to_owned())
}

/// Apps quit on drop rather than by [`App::shutdown`], for the runner's last log line.
static DROPPED: AtomicUsize = AtomicUsize::new(0);

/// How many apps were quit on drop so far.
pub fn quit_on_drop() -> usize {
    DROPPED.load(Ordering::Relaxed)
}

/// A tandem app running in the background on its own temp state.
#[derive(Debug)]
pub struct App {
    /// The run's ID, in its folder and socket path.
    id: String,
    /// `/tmp/tandem-bench-<id>`.
    dir: PathBuf,
    /// The bundle's main executable, to match the PID against.
    shell: PathBuf,
    /// The app's PID, once it is up.
    pid: Option<u32>,
    /// Whether `open` may have started it, so a drop must look for it.
    opened: bool,
    /// Whether it was shut down already.
    done: bool,
}

impl App {
    /// Launches the bundle at `app` with a fresh temp profile and waits until its MCP
    /// socket answers. `env` adds variables, such as test-only settings. `recipes` is a
    /// folder of recipe files to start the profile with.
    pub async fn launch(
        app: &Path,
        env: &[(String, String)],
        recipes: Option<&Path>,
    ) -> Result<Self, AgentbenchError> {
        Self::launch_with(app, env, |profile| match recipes {
            Some(recipes) => {
                super::replay::copy_dir(recipes, &profile.join(tandem_recipes::store::DIR))
            }
            None => Ok(()),
        })
        .await
    }

    /// Launches as [`App::launch`] does, after `seed` fills the fresh profile folder,
    /// such as with a settings file. A variable in `env` takes the place of a default.
    pub async fn launch_with(
        app: &Path,
        env: &[(String, String)],
        seed: impl FnOnce(&Path) -> Result<(), AgentbenchError>,
    ) -> Result<Self, AgentbenchError> {
        let shell = app.join("Contents/MacOS/tandem-shell");
        if !shell.is_file() {
            return Err(fail(format!(
                "no app at {}. Build it with: just bundle-shell",
                app.display()
            )));
        }
        let id = short_id();
        let dir = PathBuf::from(format!("{}{id}", procs::DIR_PREFIX));
        std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
        // From here the guard owns the folder, so every early return cleans it up.
        let mut guard = Self {
            id,
            dir,
            shell,
            pid: None,
            opened: false,
            done: false,
        };
        let owner = guard.dir.join(procs::OWNER_FILE);
        std::fs::write(&owner, std::process::id().to_string()).map_err(|e| io(&owner, e))?;
        let profile = guard.profile();
        std::fs::create_dir_all(&profile).map_err(|e| io(&profile, e))?;
        seed(&profile)?;
        let mut vars = vec![
            ("TANDEM_PROFILE".to_owned(), path(&guard.profile())),
            ("TANDEM_SOCKET".to_owned(), path(&guard.socket())),
            ("TANDEM_CEF_CACHE".to_owned(), path(&guard.dir.join("cef"))),
            ("TANDEM_LAUNCH_BACKGROUND".to_owned(), "1".to_owned()),
            ("TANDEM_TELEMETRY".to_owned(), "off".to_owned()),
            // No human answers approval cards in a benchmark. A task or script about
            // asking turns them back on with [`approvals_on`].
            (APPROVALS.to_owned(), "0".to_owned()),
            ("NO_COLOR".to_owned(), "1".to_owned()),
            ("RUST_LOG".to_owned(), "info".to_owned()),
        ];
        for (key, value) in env {
            match vars.iter_mut().find(|(k, _)| k == key) {
                Some(var) => var.1.clone_from(value),
                None => vars.push((key.clone(), value.clone())),
            }
        }

        let log = guard.log();
        let mut open = tokio::process::Command::new("open");
        open.args(["-g", "-j", "-n", "-a"]).arg(app);
        open.arg("--stdout").arg(&log).arg("--stderr").arg(&log);
        for (key, value) in &vars {
            open.arg("--env").arg(format!("{key}={value}"));
        }
        guard.opened = true;
        let status = open.status().await.map_err(|e| io(Path::new("open"), e))?;
        if !status.success() {
            return Err(fail(format!("open -g -j failed with {status}")));
        }

        let started = Instant::now();
        let pid = loop {
            if let Some(pid) = guard.find().await {
                break pid;
            }
            if started.elapsed() > START_WITHIN {
                return Err(fail("the app never started".to_owned()));
            }
            tokio::time::sleep(POLL).await;
        };
        guard.pid = Some(pid);
        let socket = guard.socket();
        while UnixStream::connect(&socket).is_err() {
            if !procs::alive(pid) {
                return Err(fail(format!("the app exited early. See {}", log.display())));
            }
            if started.elapsed() > READY_WITHIN {
                return Err(fail(format!("no answer on {}", socket.display())));
            }
            tokio::time::sleep(POLL).await;
        }
        tracing::debug!(pid, ms = started.elapsed().as_millis() as u64, "app ready");
        Ok(guard)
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
    pub fn log(&self) -> PathBuf {
        self.dir.join("app.log")
    }

    /// Quits the app with SIGTERM, killing it if it does not exit in time. Copies its
    /// log to `keep_log`, then removes its temp state.
    pub async fn shutdown(mut self, keep_log: Option<&Path>) -> Result<(), AgentbenchError> {
        self.done = true;
        let pid = self.pid;
        let clean = match pid {
            Some(pid) => tokio::task::spawn_blocking(move || procs::stop(pid))
                .await
                .unwrap_or(false),
            None => true,
        };
        let kept = keep_log.map(|to| {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
            }
            std::fs::copy(self.log(), to).map_err(|e| io(&self.log(), e))
        });
        std::fs::remove_dir_all(&self.dir).map_err(|e| io(&self.dir, e))?;
        if let Some(Err(err)) = kept {
            return Err(err);
        }
        if clean {
            Ok(())
        } else {
            Err(fail("the app did not quit on SIGTERM".to_owned()))
        }
    }

    /// Looks for the app by its socket, off the async threads.
    async fn find(&self) -> Option<u32> {
        let (shell, id) = (self.shell.clone(), self.id.clone());
        tokio::task::spawn_blocking(move || procs::find_app(&shell, &id))
            .await
            .ok()
            .flatten()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        // `open` may have started the app before its PID was seen. Give it the time
        // a launch gets, so it never outlives its folder.
        let mut pid = self.pid;
        if pid.is_none() && self.opened {
            let started = Instant::now();
            while pid.is_none() && started.elapsed() < START_WITHIN {
                pid = procs::find_app(&self.shell, &self.id);
                if pid.is_none() {
                    std::thread::sleep(POLL);
                }
            }
        }
        let clean = pid.is_none_or(procs::stop);
        let removed = std::fs::remove_dir_all(&self.dir).is_ok();
        DROPPED.fetch_add(1, Ordering::Relaxed);
        tracing::warn!(
            pid, clean, removed, dir = %self.dir.display(),
            "quit a bench app and removed its folder"
        );
    }
}

fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_owned()
}

fn path(p: &Path) -> String {
    p.display().to_string()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_run_id_names_a_bench_folder_and_socket() {
        let id = short_id();
        assert_eq!(
            procs::dir_id(&format!("tandem-bench-{id}")),
            Some(id.as_str())
        );
        let socket = format!("{}{id}/tandem.sock", procs::DIR_PREFIX);
        assert_eq!(procs::bench_id(&socket), Some(id.as_str()));
    }

    #[tokio::test]
    async fn a_missing_bundle_launches_nothing() {
        let err = App::launch(Path::new("/nonexistent/tandem-shell.app"), &[], None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("just bundle-shell"));
    }

    #[test]
    fn dropping_a_guard_that_never_opened_removes_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("run");
        std::fs::create_dir_all(run.join("profile")).unwrap();
        let guard = App {
            id: short_id(),
            dir: run.clone(),
            shell: PathBuf::from("/nonexistent"),
            pid: None,
            opened: false,
            done: false,
        };
        drop(guard);
        assert!(!run.exists());
    }
}
