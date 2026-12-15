//! Crash reports, from two places.
//!
//! - Rust panics. [`install_panic_hook`] writes a report to
//!   `<profile>/telemetry/crashes/` as the panic happens. It sends nothing then.
//! - Native crashes, such as a fault inside Chromium. macOS writes those itself, to
//!   `~/Library/Logs/DiagnosticReports/`. `ips` reads the ones from tandem.
//!
//! On the next launch, with crash reports on, both become PostHog `$exception`
//! events. With them off, they are deleted unread.

mod ips;
mod panic;

pub(crate) use ips::native_reports;
pub use panic::install_panic_hook;
pub(crate) use panic::take_panic_reports;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The most frames a report keeps.
pub(crate) const MAX_FRAMES: usize = 40;

/// One stack frame, with nothing but names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Frame {
    /// The function, such as `tandem_broker::Broker::open_tab`.
    pub(crate) function: String,
    /// The source file, cut to the repo or crate, if known.
    pub(crate) file: Option<String>,
    /// The line, if known.
    pub(crate) line: Option<u32>,
    /// The binary or library it is in, for native frames.
    pub(crate) module: Option<String>,
    /// Where in that binary, for native frames, so `atos` can name it later.
    #[serde(default)]
    pub(crate) offset: Option<u64>,
}

/// One crash, ready to become an `$exception` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Crash {
    /// The kind, such as `panic` or `EXC_BAD_ACCESS`.
    pub(crate) kind: String,
    /// What went wrong, scrubbed.
    pub(crate) message: String,
    /// The process, such as `tandem-shell` or `tandem-shell Helper (Renderer)`.
    pub(crate) process: String,
    /// tandem's version when it crashed.
    pub(crate) version: String,
    /// Innermost first.
    pub(crate) frames: Vec<Frame>,
    /// The UUID of each binary the frames are in, by name, to find its symbols.
    #[serde(default)]
    pub(crate) images: BTreeMap<String, String>,
}

impl Crash {
    /// The properties of the `$exception` event PostHog's error tracking reads.
    pub(crate) fn properties(&self) -> Map<String, Value> {
        // PostHog wants the outermost frame first.
        let frames: Vec<Value> = self
            .frames
            .iter()
            .rev()
            .map(|f| {
                json!({
                    "platform": "custom",
                    "lang": "rust",
                    "function": f.function,
                    "filename": f.file,
                    "lineno": f.line,
                    "module": f.module,
                    "image_offset": f.offset.map(|o| format!("0x{o:x}")),
                    "in_app": f.function.starts_with("tandem") || f.file.as_deref().is_some_and(|p| p.starts_with("crates/") || p.starts_with("apps/")),
                    "resolved": true,
                })
            })
            .collect();
        let value = json!({
            "$exception_fingerprint": self.fingerprint(),
            "crate": self.crate_name(),
            "error_kind": self.kind,
            "$exception_list": [{
                "type": self.kind,
                "value": self.message,
                "mechanism": { "handled": false, "synthetic": false },
                "stacktrace": { "type": "resolved", "frames": frames },
            }],
            "process": self.process,
            "crashed_version": self.version,
            "image_uuids": self.images,
        });
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }
}

impl Crash {
    /// The frames that say where it went wrong: tandem's own when there are
    /// any, innermost first, else the innermost of all.
    fn telling_frames(&self) -> Vec<&Frame> {
        let ours: Vec<&Frame> = self.frames.iter().filter(|f| is_ours(f)).take(3).collect();
        if ours.is_empty() {
            self.frames.iter().take(3).collect()
        } else {
            ours
        }
    }

    /// A key PostHog groups reports by: the kind, the process and the telling
    /// frames, with build-specific hashes and offsets taken out so one bug keeps
    /// one key across builds.
    pub(crate) fn fingerprint(&self) -> String {
        let mut key = format!("{}|{}", self.kind, self.process);
        for f in self.telling_frames() {
            key.push('|');
            key.push_str(&stable_name(&f.function));
        }
        format!("{:016x}", fnv1a(key.as_bytes()))
    }

    /// The tandem crate the crash happened in, such as `tandem_broker`, or for a
    /// crash outside tandem's code, where: `cef`, `system` or `other`.
    pub(crate) fn crate_name(&self) -> String {
        if let Some(name) = self.frames.iter().find_map(|f| tandem_crate(&f.function)) {
            return name;
        }
        let module = self
            .frames
            .first()
            .and_then(|f| f.module.as_deref())
            .unwrap_or("");
        if module.contains("Chromium Embedded Framework") {
            "cef".to_owned()
        } else if module.is_empty() {
            "other".to_owned()
        } else {
            "system".to_owned()
        }
    }
}

fn is_ours(f: &Frame) -> bool {
    tandem_crate(&f.function).is_some()
}

/// The first `tandem_*` crate a function name holds. Works on plain names and
/// on Rust's v0 mangled ones, where the crate shows as `16tandem_telemetry`.
fn tandem_crate(function: &str) -> Option<String> {
    let at = function.find("tandem_")?;
    let name: String = function[at..]
        .chars()
        .take_while(|c| c.is_ascii_lowercase() || *c == '_')
        .collect();
    let name = name.trim_end_matches('_');
    (name.len() > "tandem_".len()).then(|| name.to_owned())
}

/// A function name without what changes between builds: a `+offset` and the
/// crate hashes in v0 mangled names, such as `Cs1SSuMAdGM58_`.
fn stable_name(function: &str) -> String {
    let name = function.split('+').next().unwrap_or(function);
    if !name.starts_with("_R") {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(at) = rest.find("Cs") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let len = after
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .count();
        if after[len..].starts_with('_') {
            rest = &after[len + 1..];
        } else {
            out.push_str("Cs");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// FNV-1a, 64 bits. Stable across Rust versions, unlike `DefaultHasher`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crashes_read_as_posthog_exceptions() {
        let crash = Crash {
            kind: "panic".into(),
            message: "boom".into(),
            process: "tandem-shell".into(),
            version: "0.0.0".into(),
            images: BTreeMap::new(),
            frames: vec![
                Frame {
                    function: "tandem_broker::inner".into(),
                    file: Some("crates/tandem-broker/src/lib.rs".into()),
                    line: Some(3),
                    module: None,
                    offset: None,
                },
                Frame {
                    function: "std::rt::main".into(),
                    file: None,
                    line: None,
                    module: None,
                    offset: None,
                },
            ],
        };
        let p = crash.properties();
        let e = &p["$exception_list"][0];
        assert_eq!(e["type"], "panic");
        assert_eq!(e["mechanism"]["handled"], false);
        let frames = &e["stacktrace"]["frames"];
        assert_eq!(frames[0]["function"], "std::rt::main");
        assert_eq!(frames[1]["in_app"], true);
        assert_eq!(frames[0]["in_app"], false);
        assert_eq!(p["crate"], "tandem_broker");
        assert_eq!(p["error_kind"], "panic");
        assert_eq!(p["$exception_fingerprint"].as_str().map(str::len), Some(16));
    }

    fn native(functions: &[&str], module: &str) -> Crash {
        Crash {
            kind: "EXC_BAD_ACCESS".into(),
            message: "SIGSEGV".into(),
            process: "tandem-shell".into(),
            version: "0.1.0".into(),
            images: BTreeMap::new(),
            frames: functions
                .iter()
                .map(|f| Frame {
                    function: (*f).into(),
                    file: None,
                    line: None,
                    module: Some(module.into()),
                    offset: None,
                })
                .collect(),
        }
    }

    #[test]
    fn one_bug_keeps_one_fingerprint_across_builds() {
        let a = native(
            &[
                "_RNvMsz_NtCs1SSuMAdGM58_3std5dying_nextCsf3bunghHuyk_16tandem_telemetry",
                "main",
            ],
            "tandem-shell",
        );
        let b = native(
            &[
                "_RNvMsz_NtCs9XXuQQdGM00_3std5dying_nextCsAAAAAAAAAA_16tandem_telemetry",
                "main",
            ],
            "tandem-shell",
        );
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_eq!(a.crate_name(), "tandem_telemetry");
        let c = native(
            &["Chromium Embedded Framework+2326544"],
            "Chromium Embedded Framework",
        );
        let d = native(
            &["Chromium Embedded Framework+99"],
            "Chromium Embedded Framework",
        );
        assert_eq!(c.fingerprint(), d.fingerprint());
        assert_eq!(c.crate_name(), "cef");
        assert_ne!(a.fingerprint(), c.fingerprint());
        assert_eq!(
            native(&["__pthread_kill"], "libsystem_kernel.dylib").crate_name(),
            "system"
        );
    }
}
