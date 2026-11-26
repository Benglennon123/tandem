//! A background writer, so callers on a UI thread never wait on SQLite.
//!
//! [`HistoryWriter`] queues visits and titles for one thread that owns the writes.
//! Writes keep their order. Reads still go to the [`HistoryStore`] directly, and see
//! a queued write once the thread has run it, usually within a millisecond.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::SystemTime;

use crate::{HistoryError, HistoryStore, Visitor};

/// One queued write.
enum Job {
    Visit {
        url: String,
        title: String,
        visitor: Visitor,
        at: SystemTime,
    },
    Title {
        url: String,
        title: String,
    },
    Clear {
        since: Option<SystemTime>,
        done: Sender<Result<(), HistoryError>>,
    },
    Flush(Sender<()>),
}

/// Writes history on a thread of its own. Dropping it finishes the queued writes.
#[derive(Debug)]
pub struct HistoryWriter {
    store: Arc<HistoryStore>,
    tx: Option<Sender<Job>>,
    handle: Option<JoinHandle<()>>,
}

impl HistoryWriter {
    /// Starts a writer thread for `store`.
    pub fn start(store: Arc<HistoryStore>) -> Result<Self, HistoryError> {
        let (tx, rx) = mpsc::channel();
        let thread_store = Arc::clone(&store);
        let handle = std::thread::Builder::new()
            .name("tandem-history-writer".to_owned())
            .spawn(move || run(&thread_store, &rx))?;
        Ok(Self {
            store,
            tx: Some(tx),
            handle: Some(handle),
        })
    }

    /// The store this writer writes to. Read from it directly.
    #[must_use]
    pub fn store(&self) -> &Arc<HistoryStore> {
        &self.store
    }

    /// Queues [`HistoryStore::record_visit`].
    pub fn record_visit(&self, url: &str, title: &str, visitor: &Visitor, at: SystemTime) {
        self.send(Job::Visit {
            url: url.to_owned(),
            title: title.to_owned(),
            visitor: visitor.clone(),
            at,
        });
    }

    /// Queues [`HistoryStore::set_title`].
    pub fn set_title(&self, url: &str, title: &str) {
        self.send(Job::Title {
            url: url.to_owned(),
            title: title.to_owned(),
        });
    }

    /// Clears history after every queued write, and waits for it.
    ///
    /// Waits, because the human asked for it and the next read must not show what was
    /// cleared. Queued writes are few and small, so the wait is short.
    pub fn clear(&self, since: Option<SystemTime>) -> Result<(), HistoryError> {
        let (done, result) = mpsc::channel();
        self.send(Job::Clear { since, done });
        result.recv().unwrap_or(Err(HistoryError::WriterStopped))
    }

    /// Waits until every queued write has run.
    pub fn flush(&self) {
        let (done, wait) = mpsc::channel();
        self.send(Job::Flush(done));
        // An error means the thread is gone, so there is nothing left to wait for.
        let _ = wait.recv();
    }

    fn send(&self, job: Job) {
        let sent = self.tx.as_ref().is_some_and(|tx| tx.send(job).is_ok());
        if !sent {
            tracing::warn!("history writer stopped, a write was dropped");
        }
    }
}

impl Drop for HistoryWriter {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            tracing::error!("history writer thread panicked");
        }
    }
}

/// Runs jobs in order until every sender is gone.
fn run(store: &HistoryStore, rx: &Receiver<Job>) {
    while let Ok(job) = rx.recv() {
        match job {
            Job::Visit {
                url,
                title,
                visitor,
                at,
            } => {
                if let Err(error) = store.record_visit(&url, &title, &visitor, at) {
                    tracing::warn!(%error, "could not record a visit");
                }
            }
            Job::Title { url, title } => {
                if let Err(error) = store.set_title(&url, &title) {
                    tracing::warn!(%error, "could not save a page title");
                }
            }
            Job::Clear { since, done } => {
                let _ = done.send(store.clear(since));
            }
            Job::Flush(done) => {
                let _ = done.send(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn writer() -> anyhow::Result<HistoryWriter> {
        Ok(HistoryWriter::start(Arc::new(HistoryStore::in_memory()?))?)
    }

    #[test]
    fn queued_writes_land_in_order() -> anyhow::Result<()> {
        let w = writer()?;
        let now = SystemTime::now();
        w.record_visit("https://a.example/", "", &Visitor::Human, now);
        w.set_title("https://a.example/", "A");
        w.flush();
        let entry = w.store().get("https://a.example/")?;
        assert_eq!(entry.map(|e| e.title), Some("A".to_owned()));
        Ok(())
    }

    #[test]
    fn clear_runs_after_queued_writes() -> anyhow::Result<()> {
        let w = writer()?;
        w.record_visit(
            "https://a.example/",
            "A",
            &Visitor::Human,
            SystemTime::now(),
        );
        w.clear(None)?;
        assert!(w.store().get("https://a.example/")?.is_none());
        Ok(())
    }

    #[test]
    fn drop_finishes_queued_writes() -> anyhow::Result<()> {
        let store = Arc::new(HistoryStore::in_memory()?);
        let w = HistoryWriter::start(Arc::clone(&store))?;
        w.record_visit(
            "https://a.example/",
            "A",
            &Visitor::Human,
            SystemTime::now(),
        );
        drop(w);
        assert!(store.get("https://a.example/")?.is_some());
        Ok(())
    }
}
