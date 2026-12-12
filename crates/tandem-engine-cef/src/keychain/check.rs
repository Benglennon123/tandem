//! Looks Chromium's key up before Chromium starts, off the main thread.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use super::gate::{self, Lookup, NO_ANSWER, Problem};
use super::{lookup, marker, settle};

/// How long to wait for macOS to answer at all. Past it the human is told, rather than
/// left with no window.
const ANSWER_WITHIN: Duration = Duration::from_secs(8);

/// How often, and how many times, a run with no key at launch looks for the one
/// Chromium made, to remember it. Chromium makes it as it opens its cookies. A quit
/// looks once more.
const NOTE_EVERY: Duration = Duration::from_secs(1);
const NOTE_TRIES: u32 = 30;

/// The check of one launch. It runs beside the rest of the launch from [`Check::begin`]
/// on, so [`Check::problem`] mostly finds the answer waiting.
#[derive(Debug)]
pub struct Check {
    root: PathBuf,
    pending: Option<Receiver<Lookup>>,
}

impl Check {
    /// Starts looking the key up, for the data under `root`, CEF's root folder. `None`
    /// in a build on the mock keychain, which has no key to lose.
    #[must_use]
    pub fn begin(root: &Path) -> Option<Self> {
        if super::real() {
            super::test_key::drop_copies();
        }
        super::real().then(|| Self {
            root: root.to_path_buf(),
            pending: Some(look(root)),
        })
    }

    /// What stops Chromium from starting, if anything. Waits for the lookup, and starts
    /// a new one when called again.
    pub fn problem(&mut self) -> Option<Problem> {
        let pending = self.pending.take().unwrap_or_else(|| look(&self.root));
        let found = pending
            .recv_timeout(ANSWER_WITHIN)
            .unwrap_or(Lookup::Failed(NO_ANSWER));
        let used = marker::used(&self.root);
        let problem = gate::problem(found, used);
        match problem {
            None => tracing::info!(?found, used, "chromium's key checked"),
            Some(problem) => {
                tracing::warn!(
                    ?problem,
                    ?found,
                    used,
                    "chromium must not start without its key"
                );
            }
        }
        problem
    }
}

/// Looks the key up on a thread of its own, trying again for a short moment.
fn look(root: &Path) -> Receiver<Lookup> {
    let (send, receive) = channel();
    let root = root.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("tandem-key-check".to_owned())
        .spawn(move || {
            let began = Instant::now();
            let found = gate::look(marker::used(&root), lookup::lookup, std::thread::sleep);
            crate::startup::log("chromium key lookup", began.elapsed());
            let _ = send.send(found);
        });
    if let Err(error) = spawned {
        // The sender went with the closure, so the wait ends at once as a failure.
        tracing::warn!(%error, "could not look chromium's key up");
    }
    receive
}

/// Remembers that the data under `root` is under the real key, once the key is there,
/// then adds the copy of it that is missing, so it reaches the human's other Macs. Call
/// when Chromium has started. Does nothing on the mock keychain.
pub fn note_use(root: &Path) {
    if !super::real() {
        return;
    }
    let root = root.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("tandem-key-note".to_owned())
        .spawn(move || {
            for _ in 0..NOTE_TRIES {
                if note(&root) {
                    settle::settle();
                    return;
                }
                std::thread::sleep(NOTE_EVERY);
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "will remember chromium's key at quit");
    }
}

/// [`note_use`] for a quit: looks once, on this thread.
pub fn note_use_now(root: &Path) {
    if super::real() {
        note(root);
    }
}

/// Remembers the key if it is there. Returns whether it is remembered.
fn note(root: &Path) -> bool {
    if marker::used(root) {
        return true;
    }
    if lookup::lookup() != Lookup::Found {
        return false;
    }
    match marker::set_used(root) {
        Ok(()) => {
            tracing::info!("profile marked as under the keychain's key");
            true
        }
        Err(error) => {
            tracing::warn!(%error, "could not mark the profile as under the keychain's key");
            false
        }
    }
}
