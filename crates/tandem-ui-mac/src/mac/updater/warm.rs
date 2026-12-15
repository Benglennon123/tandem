//! Warms a staged update, so the first launch after it installs starts at once.
//!
//! The first time any code in a new bundle runs, macOS holds the exec while
//! `syspolicyd` runs a Gatekeeper and XProtect scan of the bundle: 1.5 to 4 s for
//! tandem. The result is kept per file, so it survives a rename but not a copy.
//! Sparkle installs by moving and swapping the staged bundle on one volume, never by
//! copying it. So once an update is extracted, tandem runs the staged bundle's main
//! executable once with [`WARM_UP_ARG`], which exits at once. The scan happens then,
//! in the background, and a relaunch into the update waits for it to end instead of
//! paying for it before `main`. See the launch findings in `docs/performance.md`.
//!
//! The main executable, not a helper: running the plain helper first still left the
//! main executable 0.6 s of checks at the next launch.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2_foundation::{NSBundle, NSRunLoop, NSRunLoopCommonModes, NSTimer};

/// The argument that makes `tandem-shell` exit before it does anything, so running it
/// only has macOS check the bundle.
pub const WARM_UP_ARG: &str = "--warm-up";

/// How many folders down Sparkle's installation folder a staged app may sit.
const DEPTH: usize = 4;

/// How long a relaunch waits for the warm-up. A scan takes up to about 4 s.
const RELAUNCH_WAIT: Duration = Duration::from_secs(10);

/// How often a waiting relaunch looks whether the warm-up ended.
const POLL: Duration = Duration::from_millis(100);

/// Whether a warm-up is running now.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Runs each staged app's main executable once on a background thread, unless a
/// warm-up is already running. Call once Sparkle has extracted or staged an update.
/// A second run on a warm bundle takes tens of milliseconds.
pub(super) fn warm_staged() {
    let Some(dir) = installation_dir() else {
        return;
    };
    let Some(name) = executable_name() else {
        return;
    };
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("update warm".into())
        .spawn(move || {
            warm(&dir, &name);
            RUNNING.store(false, Ordering::Release);
        });
    if let Err(error) = spawned {
        RUNNING.store(false, Ordering::Release);
        tracing::warn!(%error, "could not start warming the staged update");
    }
}

/// Warms the staged update, then runs `then` on the main thread, or after
/// [`RELAUNCH_WAIT`] if the warm-up has not ended by then. Call on the main thread.
pub(super) fn after_warm(then: RcBlock<dyn Fn()>) {
    warm_staged();
    let deadline = Instant::now() + RELAUNCH_WAIT;
    let began = Instant::now();
    let block = RcBlock::new(move |timer: NonNull<NSTimer>| {
        if RUNNING.load(Ordering::Acquire) && Instant::now() < deadline {
            return;
        }
        // SAFETY: the timer passed to its own block is alive while the block runs.
        unsafe { timer.as_ref().invalidate() };
        let waited_ms = began.elapsed().as_millis();
        tracing::info!(waited_ms, "relaunching into the update");
        then.call(());
    });
    // SAFETY: a repeating timer on the main run loop, which this runs on. It
    // invalidates itself once it has run `then`.
    let timer = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(POLL.as_secs_f64(), true, &block)
    };
    // SAFETY: a valid timer and the run loop's own constant.
    unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}

/// Runs the main executable of each app staged under `dir`, one after another.
fn warm(dir: &Path, name: &str) {
    let executables = staged_executables(dir, DEPTH, name);
    if executables.is_empty() {
        tracing::info!("no staged update to warm");
    }
    for executable in executables {
        let began = Instant::now();
        let ran = Command::new(&executable)
            .arg(WARM_UP_ARG)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let elapsed_ms = began.elapsed().as_millis();
        match ran {
            Ok(_) => tracing::info!(elapsed_ms, "staged update warmed"),
            Err(error) => tracing::warn!(%error, "could not warm the staged update"),
        }
    }
}

/// Where Sparkle stages updates for this app:
/// `~/Library/Caches/<bundle id>/org.sparkle-project.Sparkle/Installation`.
fn installation_dir() -> Option<PathBuf> {
    let id = NSBundle::mainBundle().bundleIdentifier()?.to_string();
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/Caches")
            .join(id)
            .join("org.sparkle-project.Sparkle/Installation"),
    )
}

/// The file name of this app's main executable, which an update keeps.
fn executable_name() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.file_name()?.to_str()?.to_owned())
}

/// The main executable, `Contents/MacOS/<name>`, of each app found under `dir`, up
/// to `depth` folders down. Symbolic links are not followed.
fn staged_executables(dir: &Path, depth: usize, name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk(dir, depth, name, &mut found);
    found
}

fn walk(dir: &Path, depth: usize, name: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "app") {
            let exe = path.join("Contents/MacOS").join(name);
            if exe.is_file() {
                found.push(exe);
            }
        } else if depth > 0 {
            walk(&path, depth - 1, name, found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "tandem-shell";

    fn app(root: &Path, at: &str) -> PathBuf {
        let macos = root.join(at).join("Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let exe = macos.join(NAME);
        std::fs::write(&exe, b"").unwrap();
        exe
    }

    #[test]
    fn finds_the_main_executable_of_a_staged_app() {
        let dir = tempfile::tempdir().unwrap();
        let exe = app(dir.path(), "com.example/abc123/tandem.app");
        assert_eq!(staged_executables(dir.path(), DEPTH, NAME), vec![exe]);
    }

    #[test]
    fn stays_within_its_depth() {
        let dir = tempfile::tempdir().unwrap();
        app(dir.path(), "a/b/c/d/e/tandem.app");
        assert!(staged_executables(dir.path(), DEPTH, NAME).is_empty());
    }

    #[test]
    fn skips_an_app_without_the_executable_and_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("x/Other.app/Contents/MacOS")).unwrap();
        assert!(staged_executables(dir.path(), DEPTH, NAME).is_empty());
        assert!(staged_executables(&dir.path().join("none"), DEPTH, NAME).is_empty());
    }
}
