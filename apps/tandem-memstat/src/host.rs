//! The Mac a benchmark runs on: what it is, keeping it awake, and taking turns
//! between browsers so a busy Mac hits each alike.

use std::process::{Command, Stdio};

use serde::Serialize;

/// The Mac the benchmark ran on.
#[derive(Debug, Serialize)]
pub struct Machine {
    /// Such as `Mac16,8`.
    pub model: String,
    /// Such as `Apple M4 Pro`.
    pub chip: String,
    /// Memory, in GB.
    pub memory_gb: u64,
    /// The macOS version.
    pub macos: String,
    /// Whether it ran on battery, which lowers clocks and changes energy.
    pub on_battery: bool,
}

/// Reads what the Mac is.
pub fn machine() -> Machine {
    let sysctl = |key: &str| command_output("sysctl", &["-n", key]);
    Machine {
        model: sysctl("hw.model"),
        chip: sysctl("machdep.cpu.brand_string"),
        memory_gb: sysctl("hw.memsize").parse::<u64>().map_or(0, |b| b >> 30),
        macos: command_output("sw_vers", &["-productVersion"]),
        on_battery: command_output("pmset", &["-g", "batt"]).contains("'Battery Power'"),
    }
}

fn command_output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

/// `items` starting at `by`, wrapping around. Each round of runs starts with the
/// next browser, so none always runs first, straight after the rest, or last, on
/// a Mac warm from the others.
pub fn rotated<T>(items: &[T], by: usize) -> impl Iterator<Item = &T> {
    let by = if items.is_empty() {
        0
    } else {
        by % items.len()
    };
    items[by..].iter().chain(&items[..by])
}

/// Keeps the display awake while the benchmark runs. A sleeping display hides the
/// pages, which throttles them and skews the numbers. Stops when dropped.
pub struct Awake(Option<std::process::Child>);

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Starts keeping the display awake, until the returned value is dropped.
pub fn keep_awake() -> Awake {
    let child = Command::new("caffeinate")
        .args(["-d", "-i", "-w"])
        .arg(std::process::id().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Err(error) = &child {
        tracing::warn!(%error, "the display may sleep during the benchmark");
    }
    Awake(child.ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_round_starts_with_the_next_browser() {
        let all = ["tandem", "chrome", "firefox"];
        let round = |by| rotated(&all, by).copied().collect::<Vec<_>>();
        assert_eq!(round(0), ["tandem", "chrome", "firefox"]);
        assert_eq!(round(1), ["chrome", "firefox", "tandem"]);
        assert_eq!(round(3), ["tandem", "chrome", "firefox"]);
        assert!(rotated::<u8>(&[], 2).next().is_none());
    }
}
