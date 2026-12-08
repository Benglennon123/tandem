//! The picture book's two threads: one for files, one for decoding.
//!
//! Writes, deletes and index saves queue on the file thread. Decoding ahead
//! has its own thread, so a prefetch never waits behind an index save, whose
//! sync can take a few milliseconds. Results come back to the main thread
//! through `post_to_ui`.

use std::sync::mpsc::{Sender, channel};
use std::thread;

use tandem_engine_cef::embed::post_to_ui;
use tandem_picture_book::{Index, Store};
use tandem_ui_mac::mac::Picture;

/// File work.
pub(super) enum FileJob {
    /// Read the index and send it to the main thread.
    Open,
    /// Write a picture.
    Write { file: u64, jpeg: Vec<u8> },
    /// Delete pictures.
    Remove(Vec<u64>),
    /// Write the index.
    Save(Box<Index>),
    /// Delete the whole book.
    Clear,
}

/// The two threads' queues.
pub(super) struct Worker {
    files: Sender<FileJob>,
    decodes: Sender<u64>,
}

impl Worker {
    /// Starts both threads on `store`. If a thread cannot start, its jobs are
    /// dropped and the book stays empty.
    pub(super) fn start(store: &Store) -> Self {
        let (files, file_jobs) = channel::<FileJob>();
        let (decodes, decode_jobs) = channel::<u64>();
        let file_store = store.clone();
        let started = thread::Builder::new()
            .name("picture-book-files".into())
            .spawn(move || {
                for job in file_jobs {
                    run(&file_store, job);
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "picture book file thread did not start");
        }
        let decode_store = store.clone();
        let started = thread::Builder::new()
            .name("picture-book-decode".into())
            .spawn(move || {
                for file in decode_jobs {
                    let picture = decode_store
                        .read(file)
                        .ok()
                        .and_then(|jpeg| Picture::decode(&jpeg));
                    post_to_ui(move || super::book::decoded(file, picture));
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "picture book decode thread did not start");
        }
        Self { files, decodes }
    }

    /// Queues file work.
    pub(super) fn files(&self, job: FileJob) {
        let _ = self.files.send(job);
    }

    /// Queues a decode of picture `file`.
    pub(super) fn decode(&self, file: u64) {
        let _ = self.decodes.send(file);
    }
}

fn run(store: &Store, job: FileJob) {
    match job {
        FileJob::Open => {
            let index = store.open();
            tracing::debug!(kb = store.disk_bytes() >> 10, "picture book on disk");
            post_to_ui(move || super::book::opened(index));
        }
        FileJob::Write { file, jpeg } => {
            if let Err(error) = store.write(file, &jpeg) {
                tracing::warn!(%error, file, "could not write a picture");
            }
        }
        FileJob::Remove(files) => store.remove(&files),
        FileJob::Save(index) => {
            if let Err(error) = store.save(&index) {
                tracing::warn!(%error, "could not write the picture book's index");
            }
        }
        FileJob::Clear => {
            if let Err(error) = store.clear() {
                tracing::warn!(%error, "could not clear the picture book");
            }
        }
    }
}
