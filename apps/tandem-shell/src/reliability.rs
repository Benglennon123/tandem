//! Reports a saved file that was damaged at launch: the session, settings or site
//! permissions. Each is read through `tandem_durable`, which falls back to the
//! copy from the write before. Only which file and how it went are sent, never
//! a path or what the file held. See `docs/telemetry.md`.

use tandem_durable::{Outcome, Read};
use tandem_telemetry::Event;

/// Reports how a file was read, if it was damaged.
pub(crate) fn report(store: &'static str, outcome: Outcome) {
    if outcome == Outcome::Clean {
        return;
    }
    tracing::warn!(
        store,
        outcome = outcome.name(),
        "a saved file was damaged and recovered"
    );
    tandem_telemetry::record(Event::StoreRecovered {
        store,
        outcome: outcome.name(),
    });
}

/// Reports how the session file was read.
pub(crate) fn session_read<T>(read: &Read<T>) {
    report("session", read.outcome());
}
