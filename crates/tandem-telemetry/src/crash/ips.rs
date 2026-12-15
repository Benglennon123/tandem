//! Native crash reports macOS wrote for tandem's processes.
//!
//! macOS saves a `.ips` file to `~/Library/Logs/DiagnosticReports/` when a process
//! crashes: one JSON header line, then a JSON body. We read the exception type and
//! the crashed thread's symbols and binary names. Nothing else: no paths, no
//! registers, no memory. The files are the system's, so we never delete them. A
//! marker file remembers the newest one already seen.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::{Crash, Frame, MAX_FRAMES};
use crate::scrub;

/// Report names start with the process name. Helpers are `tandem-shell Helper ...`.
const PREFIX: &str = "tandem-shell";

fn modified_secs(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Reads tandem's crash reports in `dir` newer than the time in `marker`, and moves
/// the marker past them. On the first run nothing older is sent. With `allowed`
/// false the marker moves and nothing is read. Only reports from `channel`'s kind of
/// build are kept. See [`from_channel`].
pub(crate) fn native_reports(
    dir: &Path,
    marker: &Path,
    allowed: bool,
    channel: &str,
) -> Vec<Crash> {
    let seen = fs::read_to_string(marker)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok());
    let mut newest = seen.unwrap_or_else(now_secs);
    let mut out = Vec::new();
    if let (Some(seen), true, Ok(entries)) = (seen, allowed, fs::read_dir(dir)) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(PREFIX) || !name.ends_with(".ips") {
                continue;
            }
            let at = modified_secs(&path);
            if at <= seen {
                continue;
            }
            newest = newest.max(at);
            if let Some(crash) = fs::read_to_string(&path).ok().and_then(|t| parse(&t))
                && from_channel(&crash.version, channel)
            {
                out.push(crash);
            }
        }
    }
    if let Some(parent) = marker.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(marker, newest.max(now_secs()).to_string());
    out
}

/// The version every build but a release carries.
const DEV_VERSION: &str = "0.0.0";

/// True when a report from a build at `version` belongs to `channel`. Every tandem
/// build on the Mac writes to the same folder, so without this a release sends the
/// crashes of dev builds and test runs, and a dev build sends the release's.
fn from_channel(version: &str, channel: &str) -> bool {
    (version == DEV_VERSION) == (channel == "dev")
}

/// One `.ips` report, or `None` when it is not a crash we can read.
pub(crate) fn parse(text: &str) -> Option<Crash> {
    let (head, body) = text.split_once('\n')?;
    let head: Value = serde_json::from_str(head).ok()?;
    let body: Value = serde_json::from_str(body).ok()?;
    let process = body["procName"]
        .as_str()
        .or_else(|| head["name"].as_str())?
        .to_owned();
    let exception = &body["exception"];
    let kind = exception["type"]
        .as_str()
        .unwrap_or("native crash")
        .to_owned();
    let message = [exception["signal"].as_str(), exception["subtype"].as_str()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let images = body["usedImages"].as_array();
    let threads = body["threads"].as_array()?;
    let faulting = body["faultingThread"]
        .as_u64()
        .and_then(|i| usize::try_from(i).ok())
        .or_else(|| threads.iter().position(|t| t["triggered"] == true))?;
    let image_of = |f: &Value| {
        f["imageIndex"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| images?.get(i))
    };
    let raw = threads.get(faulting)?["frames"].as_array()?;
    let frames: Vec<Frame> = raw
        .iter()
        .take(MAX_FRAMES)
        .map(|f| {
            let module = image_of(f)
                .and_then(|img| img["name"].as_str())
                .map(str::to_owned);
            let function = f["symbol"].as_str().map_or_else(
                || format!("{}+{}", module.as_deref().unwrap_or("?"), f["imageOffset"]),
                str::to_owned,
            );
            Frame {
                function,
                file: None,
                line: None,
                module,
                offset: f["imageOffset"].as_u64(),
            }
        })
        .collect();
    // Only names and UUIDs: an image's path can hold the user's name.
    let images = raw
        .iter()
        .take(MAX_FRAMES)
        .filter_map(|f| {
            let img = image_of(f)?;
            Some((
                img["name"].as_str()?.to_owned(),
                img["uuid"].as_str()?.to_owned(),
            ))
        })
        .collect();
    Some(Crash {
        kind,
        message: scrub::message(&message),
        process,
        version: head["app_version"].as_str().unwrap_or_default().to_owned(),
        frames,
        images,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = r#"{"app_name":"tandem-shell","app_version":"0.1.0","bug_type":"309","name":"tandem-shell"}
{"procName":"tandem-shell","exception":{"type":"EXC_BAD_ACCESS","signal":"SIGSEGV","subtype":"KERN_INVALID_ADDRESS at 0x10"},"faultingThread":1,"threads":[{"frames":[]},{"triggered":true,"frames":[{"imageIndex":0,"imageOffset":42,"symbol":"cef::Browser::load"},{"imageIndex":1,"imageOffset":7}]}],"usedImages":[{"name":"Chromium Embedded Framework","path":"/Users/sam/x","uuid":"4c4c446a-5555-3144-a13f-81245d2b0575"},{"name":"tandem-shell"}]}"#;

    #[test]
    fn reads_the_crashed_thread_and_no_paths() {
        let Some(crash) = parse(REPORT) else {
            panic!("report did not parse");
        };
        assert_eq!(crash.kind, "EXC_BAD_ACCESS");
        assert_eq!(crash.message, "SIGSEGV KERN_INVALID_ADDRESS at 0x10");
        assert_eq!(crash.version, "0.1.0");
        assert_eq!(crash.frames.len(), 2);
        assert_eq!(crash.frames[0].function, "cef::Browser::load");
        assert_eq!(
            crash.frames[0].module.as_deref(),
            Some("Chromium Embedded Framework")
        );
        assert_eq!(crash.frames[1].function, "tandem-shell+7");
        assert_eq!(crash.frames[0].offset, Some(42));
        assert_eq!(
            crash
                .images
                .get("Chromium Embedded Framework")
                .map(String::as_str),
            Some("4c4c446a-5555-3144-a13f-81245d2b0575")
        );
        assert!(!format!("{crash:?}").contains("/Users"));
    }

    #[test]
    fn the_first_run_sends_nothing_old() {
        let Ok(dir) = tempfile::tempdir() else {
            return;
        };
        let reports = dir.path().join("reports");
        let _ = fs::create_dir_all(&reports);
        let _ = fs::write(reports.join("tandem-shell-2026-01-01.ips"), REPORT);
        let marker = dir.path().join("native-seen");
        assert!(native_reports(&reports, &marker, true, "release").is_empty());
        assert!(marker.exists());
    }

    #[test]
    fn newer_reports_are_read_once() {
        let Ok(dir) = tempfile::tempdir() else {
            return;
        };
        let reports = dir.path().join("reports");
        let _ = fs::create_dir_all(&reports);
        let marker = dir.path().join("native-seen");
        let _ = fs::write(&marker, "0");
        let _ = fs::write(reports.join("tandem-shell-2026-01-01.ips"), REPORT);
        let _ = fs::write(reports.join("Safari-2026-01-01.ips"), REPORT);
        assert_eq!(native_reports(&reports, &marker, true, "release").len(), 1);
        assert!(native_reports(&reports, &marker, true, "release").is_empty());
    }

    #[test]
    fn each_channel_sends_only_its_own_builds_crashes() {
        assert!(from_channel("0.2.5", "release"));
        assert!(!from_channel("0.0.0", "release"));
        assert!(from_channel("0.0.0", "dev"));
        assert!(!from_channel("0.2.5", "dev"));
        let Ok(dir) = tempfile::tempdir() else {
            return;
        };
        let reports = dir.path().join("reports");
        let _ = fs::create_dir_all(&reports);
        let marker = dir.path().join("native-seen");
        let _ = fs::write(&marker, "0");
        let _ = fs::write(reports.join("tandem-shell-2026-01-01.ips"), REPORT);
        assert!(native_reports(&reports, &marker, true, "dev").is_empty());
    }
}
