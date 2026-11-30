//! Code mode: runs JavaScript an agent wrote, in a fresh V8 isolate, against an API the
//! host provides.
//!
//! Instead of one tool call per step, the agent writes a short program. Each API call in
//! it becomes a [`HostCall`] the host answers. Only what the program returns or logs goes
//! back to the agent, so large intermediate results, such as a full accessibility tree,
//! never enter its context.
//!
//! The sandbox has nothing but the JavaScript language, `console`, the WHATWG `URL` and
//! `URLSearchParams`, and the bindings the host installs. No network, no file system, no timers. Every run gets its own isolate,
//! with a wall-clock limit, a heap limit and a cap on output. See [`Limits`].
//!
//! The host's bindings are plain JavaScript that call `__codeMode.call(op, args)`. That
//! returns the host's answer, or throws its error message. Calls are synchronous: the
//! script thread waits for each answer. `await` on them still works.
//!
//! The runtime sits behind the `v8` feature. Without it, [`AVAILABLE`] is false and
//! nothing can run.

#[cfg_attr(not(feature = "v8"), allow(dead_code))]
mod errors;
#[cfg(feature = "v8")]
mod runtime;
#[cfg_attr(not(feature = "v8"), allow(dead_code))]
mod url;

use std::sync::mpsc;
use std::time::Duration;

use serde_json::Value;

/// Whether this build can run code. False without the `v8` feature.
pub const AVAILABLE: bool = cfg!(feature = "v8");

/// Errors that stop a run before the agent's code gets to run.
///
/// Errors in the agent's code are not this type. They come back in [`Outcome::result`].
#[derive(Debug, thiserror::Error)]
pub enum CodeModeError {
    /// The script thread could not start.
    #[error("code mode thread failed to start: {0}")]
    Thread(String),
    /// The runtime or the host bindings failed to set up.
    #[error("code mode setup failed: {0}")]
    Setup(String),
}

/// What one run may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Wall-clock budget for the whole run, host calls included.
    pub time: Duration,
    /// Most bytes the V8 heap may grow to.
    pub heap_bytes: usize,
    /// Most bytes of logs kept. Later lines are dropped and counted.
    pub log_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(60),
            heap_bytes: 128 * 1024 * 1024,
            log_bytes: 32 * 1024,
        }
    }
}

/// The result of one run.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The value the code returned, as JSON, or why it failed: an uncaught error with
    /// the line of the agent's code it came from, a syntax error, or a limit it hit.
    pub result: Result<Value, String>,
    /// What the code wrote with `console`, in order.
    pub logs: Vec<String>,
}

/// One API call from the agent's code, waiting for the host's answer.
#[derive(Debug)]
pub struct HostCall {
    /// The operation the binding named.
    pub op: String,
    /// Its arguments, in order.
    pub args: Vec<Value>,
    /// Where the host sends the value, or an error message the code sees as a thrown `Error`.
    pub reply: mpsc::Sender<Result<Value, String>>,
}

/// Messages from the script thread to the host.
#[derive(Debug)]
pub enum HostRequest {
    /// The code called the API. Answer on [`HostCall::reply`].
    Call(HostCall),
    /// The run finished. No more messages follow.
    Done(Result<Outcome, CodeModeError>),
}

/// Runs `code` on a new thread, with `bindings` installed first.
///
/// `code` is the body of an async function: `return` a value to send it back. The thread
/// sends a [`HostRequest::Call`] for each API call and ends with one [`HostRequest::Done`].
///
/// # Errors
/// [`CodeModeError::Thread`] if the thread cannot start.
#[cfg(feature = "v8")]
pub fn spawn(
    code: String,
    bindings: &'static str,
    limits: Limits,
    host: tokio::sync::mpsc::UnboundedSender<HostRequest>,
) -> Result<(), CodeModeError> {
    std::thread::Builder::new()
        .name("tandem-codemode".into())
        .spawn(move || {
            let result = runtime::run(&code, bindings, limits, &host);
            let _ = host.send(HostRequest::Done(result));
        })
        .map(drop)
        .map_err(|e| CodeModeError::Thread(e.to_string()))
}

/// Logs one run keeps, within a byte budget.
// Only the runtime fills logs, and it needs the `v8` feature.
#[cfg_attr(not(feature = "v8"), allow(dead_code))]
#[derive(Debug, Default)]
pub(crate) struct Logs {
    lines: Vec<String>,
    bytes: usize,
    max: usize,
    dropped: usize,
}

#[cfg_attr(not(feature = "v8"), allow(dead_code))]
impl Logs {
    /// Empty logs that keep at most `max` bytes.
    pub(crate) fn new(max: usize) -> Self {
        Self {
            max,
            ..Self::default()
        }
    }

    /// Keeps `line` if it fits, else counts it as dropped.
    pub(crate) fn push(&mut self, line: String) {
        if self.dropped == 0 && self.bytes + line.len() <= self.max {
            self.bytes += line.len();
            self.lines.push(line);
        } else {
            self.dropped += 1;
        }
    }

    /// The kept lines, plus a note on how many were dropped.
    pub(crate) fn finish(mut self) -> Vec<String> {
        if self.dropped > 0 {
            self.lines.push(format!(
                "[{} more log lines dropped after {} bytes]",
                self.dropped, self.max
            ));
        }
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_stop_at_the_budget_and_say_so() {
        let mut logs = Logs::new(10);
        logs.push("12345".into());
        logs.push("6789".into());
        logs.push("toolong".into());
        // Once one line is dropped, later short ones are too, so order is never broken.
        logs.push("x".into());
        assert_eq!(
            logs.finish(),
            ["12345", "6789", "[2 more log lines dropped after 10 bytes]"]
        );
    }

    #[test]
    fn availability_follows_the_feature() {
        assert_eq!(AVAILABLE, cfg!(feature = "v8"));
    }
}
