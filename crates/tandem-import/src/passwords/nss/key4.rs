//! The keys in a Firefox or Zen profile's `key4.db`, unlocked with NSS's scheme.
//!
//! `metaData` holds the profile's global salt and an encrypted check value.
//! `nssPrivate` holds the keys that encrypt saved logins, each wrapped the same way.
//! With no primary password, both open with an empty one, so no macOS prompt shows.
//! The database is opened read only and `immutable`, in place, so a running browser's
//! lock is never touched and no copy of the keys is written anywhere.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use zeroize::Zeroizing;

use super::pbe::{self, Failed};
use crate::logins::uri_path;
use crate::{ImportError, Source};

/// The most keys read from one profile. Firefox keeps one or two. Each costs a key
/// derivation, so a damaged or hostile file must not hold the import for long.
const MAX_KEYS: i64 = 8;

/// What the check value decrypts to.
const CHECK: &[u8] = b"password-check";

/// One key that encrypts saved logins.
pub(super) struct Key {
    /// NSS's ID for the key, named by each value it encrypted.
    pub(super) id: Vec<u8>,
    /// The key: 24 bytes for 3DES, 32 for AES-256. Wiped on drop.
    pub(super) bytes: Zeroizing<Vec<u8>>,
}

/// What a profile's `key4.db` gave.
pub(super) enum Unlocked {
    /// The keys, which may be none in a profile that never saved a login.
    Keys(Vec<Key>),
    /// The profile has a primary password, and `password` was not it.
    PrimaryPassword,
}

/// Opens `profile`'s `key4.db` and unlocks its keys with `password`, which is empty
/// unless the human set a primary password.
///
/// # Errors
///
/// [`ImportError::Logins`] when the database cannot be read or uses a scheme this
/// module does not know, and the error [`Source::io_error`] gives when macOS blocks
/// the file.
pub(super) fn unlock(
    source: Source,
    profile: &Path,
    password: &[u8],
) -> Result<Unlocked, ImportError> {
    let db = profile.join("key4.db");
    if !db.exists() {
        return Ok(Unlocked::Keys(Vec::new()));
    }
    std::fs::File::open(&db).map_err(|e| source.io_error(&db, e))?;
    let failed = |reason: String| ImportError::Logins {
        path: db.clone(),
        reason,
    };
    let sql = |e: rusqlite::Error| failed(e.to_string());
    let uri = format!("file:{}?immutable=1", uri_path(&db));
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(uri, flags).map_err(sql)?;
    let meta: Option<(Vec<u8>, Vec<u8>)> = conn
        .query_row(
            "SELECT item1, item2 FROM metaData \
             WHERE id = 'password' AND typeof(item1) = 'blob' AND typeof(item2) = 'blob'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    let Some((global_salt, check)) = meta else {
        return Ok(Unlocked::Keys(Vec::new()));
    };
    let unknown = || failed("key4.db uses encryption tandem cannot read".to_owned());
    match pbe::decrypt(&check, &global_salt, password) {
        Ok(plain) if plain.as_slice() == CHECK => {}
        Ok(_) | Err(Failed::WrongPassword) => return Ok(Unlocked::PrimaryPassword),
        Err(Failed::Unknown) => return Err(unknown()),
    }
    let mut stmt = conn
        .prepare(
            "SELECT a11, a102 FROM nssPrivate \
             WHERE typeof(a11) = 'blob' AND typeof(a102) = 'blob' LIMIT ?1",
        )
        .map_err(sql)?;
    let rows = stmt
        .query_map([MAX_KEYS], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .map_err(sql)?;
    let mut keys = Vec::new();
    for row in rows {
        let (wrapped, id) = row.map_err(sql)?;
        // A key that does not open is skipped. The logins it encrypted are counted
        // as unreadable.
        if let Ok(bytes) = pbe::decrypt(&wrapped, &global_salt, password) {
            keys.push(Key { id, bytes });
        }
    }
    Ok(Unlocked::Keys(keys))
}
