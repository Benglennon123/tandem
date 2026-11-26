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
    copy_bytes(source, db, &copy)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let side = sidecar(db, suffix);
        if side.exists() {
            copy_bytes(source, &side, &sidecar(&copy, suffix))?;
        }
    }
    Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| {
        ImportError::History {
            path: db.to_owned(),
            source: e,
        }
    })
}

/// Copies only the bytes of `from`. `fs::copy` also copies extended attributes and
/// ACLs on macOS, which can fail on another app's files even when reading works.
/// A read error is the browser's, a write error is ours.
fn copy_bytes(source: Source, from: &Path, to: &Path) -> Result<(), ImportError> {
    let mut reader = fs::File::open(from).map_err(|e| source.io_error(from, e))?;
    let io = |e| ImportError::Io {
        path: to.to_owned(),
        source: e,
    };
    let mut writer = fs::File::create(to).map_err(io)?;
    std::io::copy(&mut reader, &mut writer).map_err(|e| source.io_error(from, e))?;
    Ok(())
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
