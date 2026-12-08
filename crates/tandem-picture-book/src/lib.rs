//! The picture book: a picture of every page tandem has shown, kept on disk by
//! address, so any intent to go back there can put the page on screen at once
//! while the live page loads underneath.
//!
//! [`Index`] is the plain data: which addresses have a picture, where it may
//! show, which go first when the book is full, and the privacy rules on when
//! pictures go. [`Store`] is the folder in the profile that holds the pictures
//! and the index. The app keeps the index in memory on its main thread and does
//! the file work on a thread of its own. See
//! `docs/adr/0072-seen-frames-are-kept-on-disk.md`.

pub mod index;
pub mod store;

pub use index::{Entry, Fit, Index, Kept, key_of, tab_key_of};
pub use store::Store;

/// What can go wrong with the picture book.
#[derive(Debug, thiserror::Error)]
pub enum PictureBookError {
    /// A file in the book's folder could not be read or written.
    #[error("picture book file: {0}")]
    Io(#[from] std::io::Error),
    /// The index could not be written as JSON.
    #[error("picture book index: {0}")]
    Json(#[from] serde_json::Error),
}
