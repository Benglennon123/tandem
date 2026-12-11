//! The picture book on the main thread: its index, the few pictures decoded
//! ahead, and when the index is saved.
//!
//! The index is small, so finding a picture is a map lookup. A picture decoded
//! ahead shows with no decode at all. One not decoded ahead is read from disk
//! on the spot, about 100 KB from the file cache, and decodes when first drawn,
//! as last frames do. Everything here runs on the main thread.

use std::cell::RefCell;
use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use objc2::rc::Retained;
use objc2_app_kit::NSImage;
use tandem_engine_cef::embed::post_to_ui_after;
use tandem_picture_book::{Fit, Index, Store};
use tandem_ui_mac::mac::Picture;

use super::worker::{FileJob, Worker};

/// The most pictures kept decoded ahead. At 1280 by 820 each holds about 4 MB.
const READY_MAX: usize = 3;

/// How long a picture decoded ahead waits to be shown before it goes.
const READY_FOR: Duration = Duration::from_secs(10);

/// How long after a change the index is saved, so a run of captures saves once.
const SAVE_AFTER: Duration = Duration::from_secs(5);

/// A picture decoded ahead.
struct Ready {
    file: u64,
    picture: Picture,
    at: Instant,
}

/// The book.
struct Book {
    store: Store,
    worker: Worker,
    /// None until the file thread has read it.
    index: Option<Index>,
    /// History was cleared before the index arrived: drop it when it does.
    cleared_early: bool,
    /// Profiles deleted at this launch. Their pictures go when the index arrives.
    dropped: Vec<String>,
    ready: Vec<Ready>,
    decoding: HashSet<u64>,
    save_planned: bool,
}

thread_local! {
    static BOOK: RefCell<Option<Book>> = const { RefCell::new(None) };
}

/// Seconds since the epoch, as the index counts time.
pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Opens the book in the default profile's folder, once. Its index arrives a
/// moment later, read on the file thread, without the pictures of the profiles in
/// `dropped`.
pub(super) fn open(dropped: Vec<String>) {
    BOOK.with(|b| {
        let mut book = b.borrow_mut();
        if book.is_some() {
            return;
        }
        let store = Store::in_profile(&tandem_core::paths::default_profile_dir());
        let worker = Worker::start(&store);
        worker.files(FileJob::Open);
        *book = Some(Book {
            store,
            worker,
            index: None,
            cleared_early: false,
            dropped,
            ready: Vec::new(),
            decoding: HashSet::new(),
            save_planned: false,
        });
    });
}

/// Runs `f` on the book once its index has arrived.
fn with_index<T>(f: impl FnOnce(&mut Book) -> T) -> Option<T> {
    BOOK.with(|b| {
        let mut book = b.borrow_mut();
        let book = book.as_mut()?;
        book.index.as_ref()?;
        Some(f(book))
    })
}

/// The file thread read the index.
pub(super) fn opened(index: Index) {
    BOOK.with(|b| {
        let mut book = b.borrow_mut();
        let Some(book) = book.as_mut() else { return };
        if book.cleared_early {
            book.index = Some(Index::default());
            return;
        }
        tracing::info!(
            pictures = index.len(),
            mb = index.bytes() >> 20,
            "picture book ready"
        );
        book.index = Some(index);
        let mut gone = Vec::new();
        for profile in std::mem::take(&mut book.dropped) {
            gone.extend(book.index().forget_profile(&profile));
        }
        if !gone.is_empty() {
            tracing::info!(
                pictures = gone.len(),
                "pictures of deleted profiles dropped"
            );
            book.remove(gone);
            book.changed();
        }
    });
}

impl Book {
    fn index(&mut self) -> &mut Index {
        self.index.get_or_insert_with(Index::default)
    }

    /// Deletes `files` and forgets any of them decoded ahead.
    fn remove(&mut self, files: Vec<u64>) {
        if files.is_empty() {
            return;
        }
        self.ready.retain(|r| !files.contains(&r.file));
        self.worker.files(FileJob::Remove(files));
    }

    /// Saves the index soon.
    fn changed(&mut self) {
        if self.save_planned {
            return;
        }
        self.save_planned = true;
        post_to_ui_after(SAVE_AFTER, save);
    }
}

/// Saves the index now.
fn save() {
    with_index(|book| {
        book.save_planned = false;
        let index = book.index().clone();
        book.worker.files(FileJob::Save(Box::new(index)));
    });
}

/// True when a page at `key` is worth capturing now.
pub(super) fn wants(key: &str) -> bool {
    with_index(|book| book.index().wants(key, now())).unwrap_or(false)
}

/// Keeps `jpeg` as the picture of `key`, taken in `fit`, on `site`.
pub(super) fn keep(key: &str, jpeg: Vec<u8>, fit: Fit, site: Option<String>) {
    let kept = with_index(|book| {
        let bytes = jpeg.len() as u64;
        let kept = book.index().keep(key, bytes, fit, site, now());
        book.worker.files(FileJob::Write {
            file: kept.file,
            jpeg,
        });
        let dropped = kept.gone.len();
        book.remove(kept.gone);
        book.changed();
        (dropped, book.index().len(), book.index().bytes())
    });
    if let Some((dropped, pictures, bytes)) = kept {
        tracing::debug!(pictures, kb = bytes >> 10, dropped, "picture kept");
    }
}

/// True when `key` has a picture young enough to show in some view.
pub(super) fn has(key: &str) -> bool {
    with_index(|book| {
        let now = now();
        book.index()
            .get(key)
            .is_some_and(|e| now.saturating_sub(e.taken) < tandem_picture_book::index::MAX_AGE)
    })
    .unwrap_or(false)
}

/// Drops the picture of `key`, if there is one.
pub(super) fn forget(key: &str) {
    with_index(|book| {
        if let Some(file) = book.index().forget(key) {
            book.remove(vec![file]);
            book.changed();
        }
    });
}

/// The picture of `key` for a view `place`, if one fits: decoded ahead if it
/// was, else read now to decode when drawn. Counts as a use.
pub(super) fn image(key: &str, place: Fit) -> Option<Retained<NSImage>> {
    let started = Instant::now();
    let found = with_index(|book| {
        let file = book.index().find(key, place, now())?.file;
        book.index().touch(key, now());
        book.changed();
        let ready = book.ready.iter().position(|r| r.file == file);
        if let Some(at) = ready {
            let ready = book.ready.remove(at);
            return Some((ready.picture.image(), true));
        }
        let jpeg = book.store.read(file).ok()?;
        Some((Picture::lazy_image(&jpeg)?, false))
    })
    .flatten();
    let (image, ahead) = found?;
    tracing::debug!(
        decoded_ahead = ahead,
        us = started.elapsed().as_micros(),
        "picture found"
    );
    Some(image)
}

/// Decodes the picture of `key` ahead, if it has one that fits `place`, or
/// any with no place given, and it is not decoded or decoding already.
pub(super) fn prefetch(key: &str, place: Option<Fit>) {
    with_index(|book| {
        let index = book.index();
        let found = match place {
            Some(place) => index.find(key, place, now()),
            None => index.get(key),
        };
        let Some(file) = found.map(|e| e.file) else {
            return;
        };
        if book.decoding.contains(&file) || book.ready.iter().any(|r| r.file == file) {
            return;
        }
        book.decoding.insert(file);
        book.worker.decode(file);
        tracing::debug!(file, "picture decoding ahead");
    });
}

/// The decode thread finished picture `file`.
pub(super) fn decoded(file: u64, picture: Option<Picture>) {
    BOOK.with(|b| {
        let mut book = b.borrow_mut();
        let Some(book) = book.as_mut() else { return };
        book.decoding.remove(&file);
        let Some(picture) = picture else { return };
        // It may have gone while it decoded.
        let kept = book
            .index
            .as_ref()
            .is_some_and(|index| index.files().any(|f| f == file));
        if !kept {
            return;
        }
        book.ready.push(Ready {
            file,
            picture,
            at: Instant::now(),
        });
        while book.ready.len() > READY_MAX {
            book.ready.remove(0);
        }
    });
    post_to_ui_after(READY_FOR, drop_stale_ready);
}

/// Drops pictures decoded ahead that were not shown in time.
fn drop_stale_ready() {
    BOOK.with(|b| {
        if let Some(book) = b.borrow_mut().as_mut() {
            book.ready.retain(|r| r.at.elapsed() < READY_FOR);
        }
    });
}

/// Drops every picture of `site`. Returns how many went.
pub(super) fn forget_site(site: &str) -> usize {
    with_index(|book| {
        let gone = book.index().forget_site(site);
        let n = gone.len();
        if n > 0 {
            book.remove(gone);
            book.changed();
        }
        n
    })
    .unwrap_or(0)
}

/// Drops every picture and deletes the book's folder.
pub(super) fn forget_all() -> usize {
    BOOK.with(|b| {
        let mut book = b.borrow_mut();
        let Some(book) = book.as_mut() else { return 0 };
        book.ready.clear();
        let n = match book.index.as_mut() {
            Some(index) => index.forget_all().len(),
            None => {
                book.cleared_early = true;
                0
            }
        };
        book.worker.files(FileJob::Clear);
        n
    })
}

/// Drops pictures too old to show, and the decoded ones not shown in time.
pub(super) fn expire() {
    drop_stale_ready();
    with_index(|book| {
        let gone = book.index().expire(now());
        if !gone.is_empty() {
            book.remove(gone);
            book.changed();
        }
    });
}

/// Memory is short: drops the pictures decoded ahead. Those on disk cost none.
pub(super) fn drop_decoded() {
    BOOK.with(|b| {
        if let Some(book) = b.borrow_mut().as_mut() {
            book.ready.clear();
        }
    });
}
