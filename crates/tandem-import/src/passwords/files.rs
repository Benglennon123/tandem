//! Opens another browser's password files without trusting them.
//!
//! The folder may hold anything. Only plain files of a sane size are read, so a pipe
//! never hangs the import and a huge file never fills memory. Databases open read only
//! and `immutable`, in place, and their schema may call no function with side effects.

use std::io::Read;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::logins::uri_path;
use crate::{ImportError, Source};

/// The largest file read. A real store of thousands of logins is a few megabytes.
const MAX_BYTES: u64 = 256 << 20;

/// Checks that `path` is a plain file of at most `max` bytes that macOS lets us read.
fn check(source: Source, path: &Path, max: u64) -> Result<std::fs::File, ImportError> {
    let refused = |reason: &str| ImportError::Logins {
        path: path.to_owned(),
        reason: reason.to_owned(),
    };
    // Looked at before it is opened: opening a pipe waits for its other end.
    let about = std::fs::metadata(path).map_err(|e| source.io_error(path, e))?;
    if !about.is_file() {
        return Err(refused("not a plain file"));
    }
    if about.len() > max {
        return Err(refused("the file is too large"));
    }
    std::fs::File::open(path).map_err(|e| source.io_error(path, e))
}

/// Opens the SQLite database at `path`.
///
/// # Errors
///
/// [`ImportError::Logins`] when it is no plain file, too large or no database, and the
/// error [`Source::io_error`] gives when macOS blocks it.
pub(super) fn database(source: Source, path: &Path) -> Result<Connection, ImportError> {
    check(source, path, MAX_BYTES)?;
    let uri = format!("file:{}?immutable=1", uri_path(path));
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let open = || {
        let conn = Connection::open_with_flags(uri, flags)?;
        conn.pragma_update(None, "trusted_schema", false)?;
        Ok(conn)
    };
    open().map_err(|e: rusqlite::Error| ImportError::Logins {
        path: path.to_owned(),
        reason: e.to_string(),
    })
}

/// Reads the file at `path`.
///
/// # Errors
///
/// As [`database`].
pub(super) fn bytes(source: Source, path: &Path) -> Result<Vec<u8>, ImportError> {
    let file = check(source, path, MAX_BYTES)?;
    let mut bytes = Vec::new();
    // Bounded again: the file may grow while it is read.
    file.take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| source.io_error(path, e))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_files_of_a_sane_size_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("logins.json");
        std::fs::write(&file, b"{}").unwrap();
        assert_eq!(bytes(Source::Firefox, &file).unwrap(), b"{}");
        assert!(check(Source::Firefox, &file, 1).is_err(), "too large");
        assert!(bytes(Source::Firefox, dir.path()).is_err(), "a folder");
        assert!(database(Source::Firefox, dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_in_place_of_a_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key4.db");
        let _socket = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let error = database(Source::Firefox, &path).unwrap_err();
        assert!(error.to_string().contains("not a plain file"), "{error}");
    }
}
