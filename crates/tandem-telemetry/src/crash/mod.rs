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
                    "in_app": f.function.starts_with("tandem") || f.file.as_deref().is_some_and(|p| p.starts_with("crates/") || p.starts_with("apps/")),
                    "resolved": true,
                })
            })
            .collect();
        let value = json!({
            "$exception_level": "fatal",
            "$exception_list": [{
                "type": self.kind,
                "value": self.message,
                "mechanism": { "handled": false, "synthetic": false },
                "stacktrace": { "type": "resolved", "frames": frames },
            }],
            "process": self.process,
            "crashed_version": self.version,
        });
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }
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
            frames: vec![
                Frame {
                    function: "tandem_broker::inner".into(),
                    file: Some("crates/tandem-broker/src/lib.rs".into()),
                    line: Some(3),
                    module: None,
                },
                Frame {
                    function: "std::rt::main".into(),
                    file: None,
                    line: None,
                    module: None,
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
    }
}
