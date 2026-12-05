//! Page comments: notes the human, or an agent, pins to an element of a live page,
//! for a coding agent to pick up and fix. See ADR 0058.
//!
//! This crate owns the comments of one profile on disk ([`CommentStore`]): one JSON
//! file in `<profile>/comments/`, written through `tandem-durable`, with each
//! comment's cropped screenshot beside it. It is plain data: no async, no engine.
//! The comment itself is [`tandem_core::Comment`], since the broker and the chrome
//! read it too.

mod store;

pub use store::{Change, CommentStore, DIR, Listener, MAX_COMMENTS};
pub use tandem_core::comment::{
    Comment, CommentAuthor, CommentState, ElementTarget, NewComment, Rect, Reply, Size,
};

/// Whether `TANDEM_COMMENTS` asks for page comments: `1`.
#[must_use]
pub fn enabled_by_env() -> bool {
    tandem_core::flags::COMMENTS.is_on()
}

/// Errors from the comment store.
#[derive(Debug, thiserror::Error)]
pub enum CommentsError {
    /// Reading or writing the comments file or a screenshot failed.
    #[error("comments file {path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// What went wrong.
        source: std::io::Error,
    },
    /// The comments file and its backup did not parse.
    #[error("comments file {path} does not parse: {message}")]
    Parse {
        /// The file.
        path: String,
        /// What the parser said.
        message: String,
    },
    /// No comment has this ID.
    #[error("no comment {0}")]
    Unknown(String),
    /// The text is empty.
    #[error("a comment needs some text")]
    Empty,
    /// The text is longer than [`tandem_core::comment::MAX_TEXT_CHARS`].
    #[error("a comment holds at most {max} characters")]
    TooLong {
        /// The limit.
        max: usize,
    },
    /// The page is not one a comment can be on: `http`, `https` or `file`.
    #[error("comments can only be on web pages, not {0}")]
    BadPage(String),
    /// The profile holds [`MAX_COMMENTS`] already.
    #[error("tandem keeps at most {max} comments. Delete some that are done")]
    Full {
        /// The limit.
        max: usize,
    },
}
