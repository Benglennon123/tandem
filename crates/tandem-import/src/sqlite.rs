//! Reading another browser's SQLite history without touching its files.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::{ImportError, Source};

/// Copies a database and its journal files into `scratch`, then opens the copy. The
/// browser may hold a lock on the original or be writing to it, and the original is
/// never opened. The copy is opened writable so SQLite can replay a WAL journal.
pub(crate) fn open_copy(
    source: Source,
    db: &Path,
    scratch: &Path,
    name: &str,
) -> Result<Connection, ImportError> {
    fs::create_dir_all(scratch).map_err(|e| ImportError::Io {
        path: scratch.to_owned(),
        source: e,
    })?;
    let copy = scratch.join(name);
    fs::copy(db, &copy).map_err(|e| source.io_error(db, e))?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let side = sidecar(db, suffix);
        if side.exists() {
            fs::copy(&side, sidecar(&copy, suffix)).map_err(|e| source.io_error(&side, e))?;
        }
    }
    Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| {
        ImportError::History {
            path: db.to_owned(),
            source: e,
        }
    })
}

fn sidecar(db: &Path, suffix: &str) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Wraps a query error with the database it came from.
pub(crate) fn history_error(db: &Path) -> impl Fn(rusqlite::Error) -> ImportError + '_ {
    move |source| ImportError::History {
        path: db.to_owned(),
        source,
    }
}
