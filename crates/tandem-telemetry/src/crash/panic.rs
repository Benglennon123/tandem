//! Rust panics, written down as they happen and sent on the next launch.

use std::backtrace::Backtrace;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{Crash, Frame, MAX_FRAMES};
use crate::scrub;

/// Frames from the panic machinery itself, skipped at the top of a backtrace.
const MACHINERY: [&str; 8] = [
    "std::backtrace",
    "std::panicking",
    "std::panic",
    "core::panicking",
    "core::panic",
    "rust_begin_unwind",
    "__rustc",
    "tandem_telemetry::",
];

/// Installs a panic hook that writes a report to `crashes`, then runs the hook
/// that was there before, so the panic is still logged as usual. Writes only
/// while crash reports are allowed.
pub fn install_panic_hook(crashes: PathBuf, version: String) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if crate::crash_reports_allowed() {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_default();
            let backtrace = Backtrace::force_capture().to_string();
            let crash = Crash {
                kind: "panic".to_owned(),
                message: scrub::message(&message),
                process: process_name(),
                version: version.clone(),
                frames: frames(&backtrace),
                images: std::collections::BTreeMap::new(),
            };
            write(&crashes, &crash);
        }
        previous(info);
    }));
}

fn process_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn write(dir: &Path, crash: &Crash) {
    let Ok(json) = serde_json::to_vec(crash) else {
        return;
    };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let _ = fs::write(dir.join(format!("panic-{nanos}.json")), json);
}

/// Reads and deletes the panic reports in `dir`.
pub(crate) fn take_panic_reports(dir: &Path) -> Vec<Crash> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json") {
            if let Some(crash) = fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
            {
                out.push(crash);
            }
            let _ = fs::remove_file(&path);
        }
    }
    out
}

/// The frames of a backtrace as std prints it, innermost first, without the
/// panic machinery on top.
pub(crate) fn frames(backtrace: &str) -> Vec<Frame> {
    let mut out: Vec<Frame> = Vec::new();
    for line in backtrace.lines() {
        let line = line.trim();
        if let Some(at) = line.strip_prefix("at ") {
            if let Some(last) = out.last_mut() {
                let (file, line) = split_location(at);
                last.file = Some(scrub::path(file));
                last.line = line;
            }
        } else if let Some((n, function)) = line.split_once(": ")
            && n.chars().all(|c| c.is_ascii_digit())
        {
            out.push(Frame {
                function: function.to_owned(),
                file: None,
                line: None,
                module: None,
                offset: None,
            });
        }
    }
    let skip = out
        .iter()
        .take_while(|f| MACHINERY.iter().any(|m| f.function.starts_with(m)))
        .count();
    out.into_iter().skip(skip).take(MAX_FRAMES).collect()
}

/// `path:line:column` into the path and the line.
fn split_location(at: &str) -> (&str, Option<u32>) {
    let mut parts = at.rsplitn(3, ':');
    let _column = parts.next();
    let line = parts.next().and_then(|l| l.parse().ok());
    match (line, parts.next()) {
        (Some(line), Some(file)) => (file, Some(line)),
        _ => (at, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = "   0: std::backtrace::Backtrace::force_capture
             at /rustc/abc/library/std/src/backtrace.rs:312:13
   1: tandem_telemetry::crash::panic::install_panic_hook::{{closure}}
   2: std::panicking::rust_panic_with_hook
   3: tandem_broker::Broker::open_tab
             at /Users/sam/Code/tandem/crates/tandem-broker/src/lib.rs:120:9
   4: main
";

    #[test]
    fn backtraces_lose_the_machinery_and_the_home_folder() {
        let f = frames(TRACE);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].function, "tandem_broker::Broker::open_tab");
        assert_eq!(
            f[0].file.as_deref(),
            Some("crates/tandem-broker/src/lib.rs")
        );
        assert_eq!(f[0].line, Some(120));
        assert_eq!(f[1].function, "main");
        assert_eq!(f[1].file, None);
    }

    #[test]
    fn reports_are_read_once() {
        let Ok(dir) = tempfile::tempdir() else {
            return;
        };
        let crash = Crash {
            kind: "panic".into(),
            message: "m".into(),
            process: "p".into(),
            version: "v".into(),
            frames: Vec::new(),
            images: std::collections::BTreeMap::new(),
        };
        write(dir.path(), &crash);
        assert_eq!(take_panic_reports(dir.path()), vec![crash]);
        assert!(take_panic_reports(dir.path()).is_empty());
    }
}
