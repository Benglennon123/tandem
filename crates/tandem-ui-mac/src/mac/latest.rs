//! Background workers that only care about the latest job.
//!
//! The command bar asks for history rows and search suggestions on every
//! keystroke. Only the answer for the newest input matters. A [`Latest`] worker
//! runs on its own thread, waits a short debounce for typing to settle, skips
//! jobs a newer one replaced, and drops a result if a newer job arrived while it
//! ran. Every job still gets a reply on the main thread: the result, or `None`
//! when it was skipped or dropped.
//!
//! Two workers are used, both shared by every window:
//!
//! - history: reads `history.sqlite`, no debounce.
//! - suggestions: fetches the search engine's suggest URL, with a debounce, a
//!   short timeout and a small body limit.

use std::cell::OnceCell;
use std::io::Read as _;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use tandem_history::HistoryStore;

use super::main_queue::{Ticket, ticket};
use crate::model::command::{HistoryAnswer, HistoryQuery, parse_suggestions};

/// Quiet time after a keystroke before suggestions are fetched.
const SUGGEST_DEBOUNCE: Duration = Duration::from_millis(90);
/// Longest wait for the search engine to answer.
const SUGGEST_TIMEOUT: Duration = Duration::from_millis(1500);
/// Largest suggestion answer read. Real ones are a few hundred bytes.
const SUGGEST_MAX_BYTES: u64 = 64 * 1024;

type Job<J, R> = (J, Ticket<Option<R>>);

/// A worker thread that runs the newest job and skips the rest.
pub(crate) struct Latest<J, R> {
    tx: Sender<Job<J, R>>,
}

impl<J: Send + 'static, R: Send + 'static> Latest<J, R> {
    /// Starts the worker thread. `None` if the thread could not start.
    fn start(
        name: &str,
        debounce: Duration,
        mut work: impl FnMut(J) -> R + Send + 'static,
    ) -> Option<Self> {
        let (tx, rx) = mpsc::channel::<Job<J, R>>();
        let spawned = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || run(&rx, debounce, &mut work));
        match spawned {
            Ok(_) => Some(Self { tx }),
            Err(error) => {
                tracing::error!(%error, name, "could not start a background worker");
                None
            }
        }
    }

    /// Queues `job`. `then` runs on the main thread with the result, or with
    /// `None` if a newer job replaced it. Call on the main thread.
    pub(crate) fn submit(&self, job: J, then: impl FnOnce(Option<R>) + 'static) {
        let ticket = ticket(move |result: Option<R>| then(result));
        if self.tx.send((job, ticket)).is_err() {
            tracing::warn!("background worker is gone");
        }
    }
}

fn run<J, R: Send + 'static>(
    rx: &Receiver<Job<J, R>>,
    debounce: Duration,
    work: &mut impl FnMut(J) -> R,
) {
    let mut next: Option<Job<J, R>> = None;
    loop {
        let (mut job, mut reply) = match next.take() {
            Some(job) => job,
            None => match rx.recv() {
                Ok(job) => job,
                Err(_) => return,
            },
        };
        // Let typing settle. Each newer job replaces the waiting one.
        loop {
            let newer = if debounce.is_zero() {
                rx.try_recv().ok()
            } else {
                match rx.recv_timeout(debounce) {
                    Ok(newer) => Some(newer),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => {
                        reply.complete(None);
                        return;
                    }
                }
            };
            let Some((j, r)) = newer else { break };
            reply.complete(None);
            (job, reply) = (j, r);
        }
        let result = work(job);
        // A job that came in while this one ran makes its result stale.
        match rx.try_recv() {
            Ok(newer) => {
                reply.complete(None);
                next = Some(newer);
            }
            Err(_) => reply.complete(Some(result)),
        }
    }
}

/// A history lookup: the store and what to read.
pub(crate) type HistoryJob = (Arc<HistoryStore>, HistoryQuery);

/// A suggestion fetch: the query and the URL to fetch.
pub(crate) type SuggestJob = (String, String);

/// The shared workers.
pub(crate) struct Workers {
    /// Reads history off the main thread.
    pub(crate) history: Option<Latest<HistoryJob, HistoryAnswer>>,
    /// Fetches search suggestions off the main thread.
    pub(crate) suggest: Option<Latest<SuggestJob, (String, Vec<String>)>>,
}

thread_local! {
    /// Started on first use. Only touched on the main thread.
    static WORKERS: OnceCell<Workers> = const { OnceCell::new() };
}

/// Runs `f` with the shared workers, starting them on first use. Call on the
/// main thread.
pub(crate) fn with_workers<T>(f: impl FnOnce(&Workers) -> T) -> T {
    WORKERS.with(|cell| {
        f(cell.get_or_init(|| Workers {
            history: Latest::start(
                "tandem-history-lookup",
                Duration::ZERO,
                |(store, query): HistoryJob| query.run(&store),
            ),
            suggest: Latest::start("tandem-suggest", SUGGEST_DEBOUNCE, {
                let mut client = None;
                move |(query, url): SuggestJob| {
                    let list = fetch_suggestions(&mut client, &url);
                    (query, list)
                }
            }),
        }))
    })
}

/// Fetches and reads one suggestion answer. Any failure gives no suggestions.
fn fetch_suggestions(client: &mut Option<reqwest::blocking::Client>, url: &str) -> Vec<String> {
    if client.is_none() {
        let built = reqwest::blocking::Client::builder()
            .timeout(SUGGEST_TIMEOUT)
            .user_agent("tandem")
            .build();
        match built {
            Ok(c) => *client = Some(c),
            Err(error) => {
                tracing::warn!(%error, "could not build the suggestion client");
                return Vec::new();
            }
        }
    }
    let Some(client) = client.as_ref() else {
        return Vec::new();
    };
    let response = match client.get(url).send() {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            tracing::debug!(status = %r.status(), "suggestions refused");
            return Vec::new();
        }
        Err(error) => {
            tracing::debug!(%error, "suggestions failed");
            return Vec::new();
        }
    };
    let mut body = Vec::new();
    if let Err(error) = response.take(SUGGEST_MAX_BYTES).read_to_end(&mut body) {
        tracing::debug!(%error, "suggestions cut off");
        return Vec::new();
    }
    parse_suggestions(&body)
}
