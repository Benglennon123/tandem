//! Finding and signalling the tandem apps the bench launched.
//!
//! An app launched through `open -g` is a child of launchd, not of the runner, so its
//! PID is found by its environment: the main `tandem-shell` executable whose
//! `TANDEM_SOCKET` is a bench socket, `/tmp/tandem-bench-<id>/tandem.sock`. Nothing
//! else is ever signalled, so the human's own tandem and any dev build stay untouched.
//! The parsing is pure, so its tests need no app.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where every bench run's folder starts. A short path: a Unix socket path holds at
/// most 104 bytes.
pub const DIR_PREFIX: &str = "/tmp/tandem-bench-";
/// The file in a run's folder that names the runner that owns it.
pub const OWNER_FILE: &str = "runner.pid";
/// The runner's executable name.
const RUNNER: &str = "tandem-agentbench";
/// The tail of a main tandem app executable. Helpers live under `Frameworks/`.
const SHELL_TAIL: &str = "/Contents/MacOS/tandem-shell";
/// How long an app may take to exit after SIGTERM before it is killed.
pub const QUIT_WITHIN: Duration = Duration::from_secs(15);

/// A bench-launched tandem app found running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchApp {
    /// The main `tandem-shell` process.
    pub pid: u32,
    /// Its executable.
    pub exe: String,
    /// The bench run's ID, from its socket path.
    pub id: String,
}

/// The run ID in a bench socket path, or `None` for any other socket.
pub fn bench_id(socket: &str) -> Option<&str> {
    let id = socket
        .strip_prefix(DIR_PREFIX)?
        .strip_suffix("/tandem.sock")?;
    valid_id(id).then_some(id)
}

/// The run ID in a bench folder's name, `tandem-bench-<id>`.
pub fn dir_id(name: &str) -> Option<&str> {
    let id = name.strip_prefix("tandem-bench-")?;
    valid_id(id).then_some(id)
}

/// A run ID is 8 lowercase hex digits.
fn valid_id(id: &str) -> bool {
    id.len() == 8
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether an executable path is a main tandem app, not one of its helpers.
pub fn is_shell(exe: &str) -> bool {
    exe.ends_with(SHELL_TAIL)
}

/// Whether an executable path is a bench runner.
pub fn is_runner(exe: &str) -> bool {
    Path::new(exe.trim())
        .file_name()
        .is_some_and(|n| n == RUNNER)
}

/// Parses `ps -o pid=,comm=` lines into PIDs and executables.
pub fn parse_comm(out: &str) -> Vec<(u32, String)> {
    out.lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let (pid, exe) = line.split_once(' ')?;
            Some((pid.parse().ok()?, exe.trim().to_owned()))
        })
        .collect()
}

/// The value of `key` in a `ps -E` command line, which lists the arguments then the
/// environment, each split by a space.
pub fn env_value<'a>(command: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!(" {key}=");
    let at = command.find(&needle)? + needle.len();
    let rest = &command[at..];
    Some(rest.split(' ').next().unwrap_or(rest))
}

/// Every bench-launched tandem app running now.
pub fn bench_apps() -> Vec<BenchApp> {
    let Some(all) = ps(&["-A", "-ww", "-o", "pid=,comm="]) else {
        return Vec::new();
    };
    parse_comm(&all)
        .into_iter()
        .filter(|(_, exe)| is_shell(exe))
        .filter_map(|(pid, exe)| {
            let command = ps(&["-E", "-ww", "-o", "command=", "-p", &pid.to_string()])?;
            let id = bench_id(env_value(&command, "TANDEM_SOCKET")?)?.to_owned();
            Some(BenchApp { pid, exe, id })
        })
        .collect()
}

/// The app running `shell` on run `id`'s socket, if it is up.
pub fn find_app(shell: &Path, id: &str) -> Option<u32> {
    let shell = shell.display().to_string();
    bench_apps()
        .into_iter()
        .find(|a| a.id == id && a.exe == shell)
        .map(|a| a.pid)
}

/// Bench runners running now, other than this one.
pub fn other_runners() -> Vec<u32> {
    let me = std::process::id();
    ps(&["-A", "-ww", "-o", "pid=,comm="])
        .map(|out| parse_comm(&out))
        .unwrap_or_default()
        .into_iter()
        .filter(|(pid, exe)| *pid != me && is_runner(exe))
        .map(|(pid, _)| pid)
        .collect()
}

/// Whether `pid` is a bench runner that is still running.
pub fn runner_alive(pid: u32) -> bool {
    ps(&["-ww", "-o", "comm=", "-p", &pid.to_string()]).is_some_and(|exe| is_runner(&exe))
}

/// Whether a process is still running.
pub fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Sends SIGTERM and waits up to [`QUIT_WITHIN`], then kills the app if it is still
/// there. Returns whether it quit on SIGTERM. Blocks, so async code runs it through
/// `spawn_blocking`.
pub fn stop(pid: u32) -> bool {
    signal("-TERM", pid);
    let started = Instant::now();
    while alive(pid) {
        if started.elapsed() > QUIT_WITHIN {
            signal("-KILL", pid);
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn signal(sig: &str, pid: u32) {
    let _ = Command::new("kill")
        .args([sig, &pid.to_string()])
        .stderr(Stdio::null())
        .status();
}

fn ps(args: &[&str]) -> Option<String> {
    let out = Command::new("ps").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bench_socket_gives_its_run_id() {
        assert_eq!(
            bench_id("/tmp/tandem-bench-5adc6e7c/tandem.sock"),
            Some("5adc6e7c")
        );
    }

    #[test]
    fn other_sockets_are_not_bench_sockets() {
        for socket in [
            "/Users/me/Library/Application Support/tandem/tandem.sock",
            "/tmp/tandem-dev-5adc6e7c/tandem.sock",
            "/tmp/tandem-bench-5adc6e7c/other.sock",
            "/tmp/tandem-bench-5ADC6E7C/tandem.sock",
            "/tmp/tandem-bench-../tandem.sock",
            "/tmp/tandem-bench-5adc6e7c0/tandem.sock",
        ] {
            assert_eq!(bench_id(socket), None, "{socket}");
        }
    }

    #[test]
    fn folder_names_give_run_ids() {
        assert_eq!(dir_id("tandem-bench-46bdb9be"), Some("46bdb9be"));
        assert_eq!(dir_id("tandem-bench-x"), None);
        assert_eq!(dir_id("tandem-46bdb9be"), None);
    }

    #[test]
    fn only_the_main_executable_is_the_app() {
        assert!(is_shell(
            "/w/target/bundle/tandem-shell.app/Contents/MacOS/tandem-shell"
        ));
        assert!(!is_shell(
            "/w/tandem-shell.app/Contents/Frameworks/tandem-shell Helper.app/Contents/MacOS/tandem-shell Helper"
        ));
        assert!(!is_shell("/w/tandem-shell.app/Contents/MacOS/tandem-mcp"));
    }

    #[test]
    fn runners_are_found_by_name() {
        assert!(is_runner("./target/debug/tandem-agentbench"));
        assert!(is_runner("/tmp/after/tandem-agentbench\n"));
        assert!(!is_runner("/tmp/tandem-agentbench-old"));
        assert!(!is_runner("/bin/zsh"));
    }

    #[test]
    fn ps_lines_parse_with_spaces_in_paths() {
        let out = "  71508 /Applications/tandem.app/Contents/MacOS/tandem-shell\n\
                   79626 /w/tandem-shell Helper.app/Contents/MacOS/tandem-shell Helper\n\
                   junk\n";
        let procs = parse_comm(out);
        assert_eq!(procs.len(), 2);
        assert_eq!(procs[0].0, 71508);
        assert_eq!(
            procs[1].1,
            "/w/tandem-shell Helper.app/Contents/MacOS/tandem-shell Helper"
        );
    }

    #[test]
    fn env_values_read_from_a_ps_e_line() {
        let line = "/w/Contents/MacOS/tandem-shell TANDEM_PROFILE=/tmp/tandem-bench-835fc038/profile \
                    TANDEM_SOCKET=/tmp/tandem-bench-835fc038/tandem.sock NO_COLOR=1";
        assert_eq!(
            env_value(line, "TANDEM_SOCKET"),
            Some("/tmp/tandem-bench-835fc038/tandem.sock")
        );
        assert_eq!(env_value(line, "NO_COLOR"), Some("1"));
        assert_eq!(env_value(line, "TANDEM_CEF_CACHE"), None);
    }

    #[test]
    fn the_human_tandem_has_no_bench_socket() {
        let line = "/Applications/tandem.app/Contents/MacOS/tandem-shell HOME=/Users/me";
        assert_eq!(env_value(line, "TANDEM_SOCKET").and_then(bench_id), None);
    }
}
