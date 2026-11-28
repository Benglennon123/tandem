//! Turns logged errors into `error_logged` events, so common failures show up.
//!
//! Only where the error was logged is sent: the module and the file and line.
//! The message and its fields stay on the Mac, since they can hold an address,
//! a path or a page title. Each place is sent at most once per launch.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use tracing::{Event as TracingEvent, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

use crate::event::Event;
use crate::scrub;

/// A `tracing` layer that records each place that logs an error.
///
/// Add it next to the app's formatting layer. It does nothing until telemetry
/// starts, and nothing while crash reports are off.
#[derive(Debug, Default)]
pub struct ErrorLayer {
    seen: Mutex<HashSet<(&'static str, u32)>>,
}

impl ErrorLayer {
    /// A layer that has seen nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The event for an error logged at `file:line` by `target`, or `None` when
    /// that place was already sent.
    fn first(&self, target: &str, file: &'static str, line: u32) -> Option<Event> {
        let fresh = self
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((file, line));
        fresh.then(|| Event::ErrorLogged {
            target: target.to_owned(),
            at: format!("{}:{line}", scrub::path(file)),
        })
    }
}

impl<S: Subscriber> Layer<S> for ErrorLayer {
    fn on_event(&self, event: &TracingEvent<'_>, _cx: Context<'_, S>) {
        let meta = event.metadata();
        // Our own sending errors would loop.
        if *meta.level() != Level::ERROR || meta.target().starts_with("tandem_telemetry") {
            return;
        }
        if !crate::crash_reports_allowed() {
            return;
        }
        let (Some(file), Some(line)) = (meta.file(), meta.line()) else {
            return;
        };
        if let Some(e) = self.first(meta.target(), file, line) {
            crate::record(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_is_sent_once() {
        let layer = ErrorLayer::new();
        let first = layer.first("tandem_shell::agents", "apps/tandem-shell/src/agents.rs", 9);
        assert_eq!(
            first,
            Some(Event::ErrorLogged {
                target: "tandem_shell::agents".into(),
                at: "apps/tandem-shell/src/agents.rs:9".into(),
            })
        );
        assert_eq!(layer.first("x", "apps/tandem-shell/src/agents.rs", 9), None);
        assert!(
            layer
                .first("x", "apps/tandem-shell/src/agents.rs", 10)
                .is_some()
        );
    }
}
