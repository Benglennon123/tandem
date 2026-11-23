//! HTML parsing into the lean DOM.
//!
//! Plan: implement html5ever's `TreeSink` directly on [`Document`] so parsing writes into
//! the arena with no intermediate tree. `html5ever` is already pinned in the workspace.

use crate::dom::Document;

/// Errors from parsing.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    /// The parser is not wired up yet.
    #[error("html parsing is not implemented yet")]
    NotImplemented,
}

/// Parses a full HTML document.
///
/// # Errors
/// Always returns [`ParseError::NotImplemented`] until the html5ever sink lands.
pub fn parse_document(_html: &str) -> Result<Document, ParseError> {
    Err(ParseError::NotImplemented)
}
