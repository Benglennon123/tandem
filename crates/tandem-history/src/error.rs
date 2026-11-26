//! Errors from the places store.

/// Something went wrong reading or writing history or pinned tabs.
#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    /// SQLite refused a statement or could not open the file.
    #[error("places database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The profile directory could not be created.
    #[error("places directory: {0}")]
    Io(#[from] std::io::Error),
    /// The background writer thread is gone.
    #[error("the history writer stopped")]
    WriterStopped,
}
