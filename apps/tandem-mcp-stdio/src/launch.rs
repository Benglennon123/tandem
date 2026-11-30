//! Finding and starting the tandem app, then waiting for its socket.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use tandem_core::paths::SOCKET_ENV;
use tokio::net::UnixStream;

/// Bundle ID of the macOS app. Used when this command does not run from inside it.
const BUNDLE_ID: &str = "com.tandem-browser.tandem";

/// Environment variable naming the app to start: a `.app` bundle on macOS, or the shell
/// executable elsewhere.
pub(crate) const APP_ENV: &str = "TANDEM_APP";

/// How often to retry the socket while the app starts.
const POLL: Duration = Duration::from_millis(100);

/// Connects to the tandem socket. If nothing answers and `launch` is set, starts the app
/// and waits up to `timeout` for it to serve agents.
pub(crate) async fn connect(
    path: &Path,
    launch: bool,
    timeout: Duration,
) -> anyhow::Result<UnixStream> {
    match UnixStream::connect(path).await {
        Ok(stream) => return Ok(stream),
        Err(error) if !launch => {
            return Err(error)
                .with_context(|| format!("connecting to {} (is tandem running?)", path.display()));
        }
        Err(error) => {
            tracing::info!(%error, socket = %path.display(), "tandem is not running. starting it")
        }
    }

    start_app(path)?;
    let deadline = Instant::now() + timeout;
    loop {
        tokio::time::sleep(POLL).await;
        match UnixStream::connect(path).await {
            Ok(stream) => {
                tracing::info!(socket = %path.display(), "tandem is up");
                return Ok(stream);
            }
            Err(error) if Instant::now() >= deadline => {
                return Err(error).with_context(|| {
                    format!(
                        "tandem did not start serving agents at {} within {}s",
                        path.display(),
                        timeout.as_secs()
                    )
                });
            }
            Err(_) => {}
        }
    }
}

/// The `.app` bundle this executable runs from, if any.
pub(crate) fn enclosing_app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    app_of(&exe)
}

/// `X.app` for an executable at `X.app/Contents/MacOS/<name>`.
fn app_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app";
    is_bundle.then(|| app.to_path_buf())
}

/// Starts the app in the background, detached from this process, serving on `socket`.
///
/// Stdout is MCP, so the child never inherits it.
fn start_app(socket: &Path) -> anyhow::Result<()> {
    let target = std::env::var_os(APP_ENV).map(PathBuf::from);
    let mut command = launcher(target, socket)?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    tracing::info!(command = ?command, "starting tandem");
    if cfg!(target_os = "macos") {
        // `open` exits once LaunchServices has the request, so its status says whether
        // the app was found.
        let status = command.status().context("running open")?;
        anyhow::ensure!(
            status.success(),
            "could not start the tandem app. Install it, or set {APP_ENV} to its path"
        );
    } else {
        // The shell keeps running. Do not wait for it.
        command.spawn().context("starting tandem-shell")?;
    }
    Ok(())
}

/// Environment for the app: every `TANDEM_*` variable we have, except [`APP_ENV`], and
/// the socket we will wait on.
fn app_env(socket: &Path) -> Vec<(String, std::ffi::OsString)> {
    let mut env: Vec<(String, std::ffi::OsString)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v)))
        .filter(|(k, _)| k.starts_with("TANDEM_") && k != APP_ENV && k != SOCKET_ENV)
        .collect();
    env.push((SOCKET_ENV.to_owned(), socket.as_os_str().to_owned()));
    env
}

#[cfg(target_os = "macos")]
fn launcher(target: Option<PathBuf>, socket: &Path) -> anyhow::Result<Command> {
    let mut command = Command::new("/usr/bin/open");
    // -g: do not steal focus from the agent's terminal or editor.
    command.arg("-g");
    // LaunchServices does not pass our environment on. Forward tandem's own settings.
    for (key, value) in app_env(socket) {
        command
            .arg("--env")
            .arg(format!("{key}={}", value.to_string_lossy()));
    }
    match target.or_else(enclosing_app) {
        Some(app) => command.arg("-a").arg(app),
        None => command.arg("-b").arg(BUNDLE_ID),
    };
    Ok(command)
}

#[cfg(not(target_os = "macos"))]
fn launcher(target: Option<PathBuf>, socket: &Path) -> anyhow::Result<Command> {
    let _ = BUNDLE_ID;
    let shell = match target {
        Some(shell) => shell,
        None => std::env::current_exe()
            .context("finding this executable")?
            .with_file_name("tandem-shell"),
    };
    let mut command = Command::new(shell);
    command.envs(app_env(socket));
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_enclosing_bundle() {
        let exe = Path::new("/Applications/tandem.app/Contents/MacOS/tandem-mcp");
        assert_eq!(app_of(exe), Some(PathBuf::from("/Applications/tandem.app")));
    }

    #[test]
    fn a_loose_binary_has_no_bundle() {
        assert_eq!(
            app_of(Path::new("/repo/target/debug/tandem-mcp-stdio")),
            None
        );
        assert_eq!(app_of(Path::new("/x/Contents/MacOS/tandem-mcp")), None);
    }

    #[tokio::test]
    async fn without_launch_a_missing_socket_fails_fast() {
        let dir = tempfile::tempdir().unwrap();
        let err = connect(&dir.path().join("none.sock"), false, Duration::ZERO)
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("is tandem running?"));
    }
}
