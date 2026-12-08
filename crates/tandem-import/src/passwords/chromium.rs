//! Saved passwords from Chrome, Arc and Brave: Chromium's `Login Data`, decrypted
//! with the browser's Safe Storage key.
//!
//! Stores are opened read only and `immutable`, in place, as the count in `logins`
//! does.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::keychain::SafeStorage;
use super::os_crypt::{self, Key};
use super::{Candidate, PasswordImport, SavedPassword, newest};
use crate::logins::{CHROMIUM_DBS, profiles, uri_path};
use crate::{ImportError, Source};

/// Reads every Chromium store `source` holds into `found`. Asks `storage` for the
/// browser's secret once, and not at all when nothing is saved.
pub(super) fn read(
    source: Source,
    home: &Path,
    storage: &dyn SafeStorage,
    found: &mut PasswordImport,
) -> Result<(), ImportError> {
    let dbs: Vec<_> = profiles(source, &source.data_dir(home))?
        .into_iter()
        .flat_map(|profile| CHROMIUM_DBS.map(|name| profile.join(name)))
        .filter(|db| db.exists())
        .collect();
    if dbs.is_empty() {
        return Ok(());
    }
    let key = Key::derive(&storage.secret(source)?);
    let mut candidates = Vec::new();
    for db in dbs {
        read_db(source, &db, &key, &mut candidates, found)?;
    }
    found.passwords.extend(newest(candidates));
    Ok(())
}

/// A text column as a string. `None` when it is not text or not UTF-8, which a
/// damaged store can hold. The row is then counted, and the import goes on.
fn text(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Option<String>> {
    let bytes = row.get_ref(column)?.as_bytes().ok();
    Ok(bytes.and_then(|b| std::str::from_utf8(b).ok().map(str::to_owned)))
}

/// One row of a Chromium `logins` table, before decryption. `None` where a column
/// did not hold what it should.
struct Row {
    url: Option<String>,
    signon_realm: Option<String>,
    username: Option<String>,
    value: Option<Vec<u8>>,
    used: i64,
}

/// Reads one Chromium store into `candidates`, and counts what it could not read.
fn read_db(
    source: Source,
    db: &Path,
    key: &Key,
    candidates: &mut Vec<Candidate>,
    found: &mut PasswordImport,
) -> Result<(), ImportError> {
    std::fs::File::open(db).map_err(|e| source.io_error(db, e))?;
    let err = |e: rusqlite::Error| ImportError::Logins {
        path: db.to_owned(),
        reason: e.to_string(),
    };
    let uri = format!("file:{}?immutable=1", uri_path(db));
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(uri, flags).map_err(err)?;
    // "Never save" entries and federated sign-ins hold no password. Only logins saved
    // from a form come across: an HTTP sign-in's would be filed as a form's.
    let mut stmt = conn
        .prepare(
            "SELECT origin_url, signon_realm, username_value, password_value, date_last_used \
             FROM logins \
             WHERE blacklisted_by_user = 0 AND scheme = 0 AND length(password_value) > 0",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Row {
                url: text(row, 0)?,
                signon_realm: text(row, 1)?,
                username: text(row, 2)?,
                value: row.get_ref(3)?.as_bytes().ok().map(<[u8]>::to_vec),
                used: row.get_ref(4)?.as_i64().unwrap_or(0),
            })
        })
        .map_err(err)?;
    for row in rows {
        let row = row.map_err(err)?;
        let (Some(url), Some(site), Some(username), Some(value)) =
            (row.url, row.signon_realm, row.username, row.value)
        else {
            found.unreadable += 1;
            continue;
        };
        let Some(password) = os_crypt::decrypt(key, &value) else {
            found.unreadable += 1;
            continue;
        };
        if password.is_empty() {
            continue;
        }
        candidates.push(Candidate {
            site,
            used: row.used,
            login: SavedPassword {
                url,
                username,
                password,
            },
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
    use zeroize::Zeroizing;

    use super::*;
    use crate::passwords::read_passwords;

    const SECRET: &[u8] = b"peanuts";

    /// A fixed secret, standing in for the Keychain.
    struct Fixed;

    impl SafeStorage for Fixed {
        fn secret(&self, _: Source) -> Result<Zeroizing<Vec<u8>>, ImportError> {
            Ok(Zeroizing::new(SECRET.to_vec()))
        }
    }

    /// The human said no to the prompt.
    struct Denied;

    impl SafeStorage for Denied {
        fn secret(&self, source: Source) -> Result<Zeroizing<Vec<u8>>, ImportError> {
            Err(ImportError::KeychainDenied(source))
        }
    }

    /// Encrypts as Chromium does, so tests can build stores.
    fn encrypt(plain: &str) -> Vec<u8> {
        let mut key = [0u8; 16];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(SECRET, b"saltysalt", 1003, &mut key);
        let enc = cbc::Encryptor::<aes::Aes128>::new(&key.into(), &[b' '; 16].into());
        let mut buf = vec![0u8; plain.len() + 16];
        buf[..plain.len()].copy_from_slice(plain.as_bytes());
        let sealed = enc.encrypt_padded::<Pkcs7>(&mut buf, plain.len());
        let sealed = sealed.unwrap_or_else(|e| panic!("{e:?}"));
        [b"v10".as_slice(), sealed].concat()
    }

    /// One row: realm, username, stored value, "never save", last used.
    type Login<'a> = (&'a str, &'a str, Vec<u8>, i64, i64);

    fn store(path: &Path, logins: &[Login<'_>]) {
        let conn = Connection::open(path).unwrap_or_else(|e| panic!("{e}"));
        let made = conn.execute_batch(
            "CREATE TABLE logins (origin_url TEXT, signon_realm TEXT, username_value TEXT, \
               password_value BLOB, blacklisted_by_user INTEGER, date_last_used INTEGER, \
               scheme INTEGER NOT NULL DEFAULT 0);",
        );
        assert!(made.is_ok(), "{made:?}");
        for (realm, user, value, never, used) in logins {
            let added = conn.execute(
                "INSERT INTO logins VALUES (?1, ?1, ?2, ?3, ?4, ?5, 0)",
                rusqlite::params![realm, user, value, never, used],
            );
            assert!(added.is_ok(), "{added:?}");
        }
    }

    fn chrome_home(profiles: &[(&str, &str, &[Login<'_>])]) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for (profile, db, logins) in profiles {
            let dir = Source::Chrome.data_dir(home.path()).join(profile);
            assert!(fs::create_dir_all(&dir).is_ok());
            store(&dir.join(db), logins);
        }
        home
    }

    fn summary(found: &PasswordImport) -> Vec<(String, String, String)> {
        found
            .passwords
            .iter()
            .map(|p| (p.url.clone(), p.username.clone(), p.password.to_string()))
            .collect()
    }

    #[test]
    fn decrypts_every_profile_and_both_stores() {
        let home = chrome_home(&[
            (
                "Default",
                "Login Data",
                &[("https://a.test/", "ann", encrypt("one"), 0, 1)],
            ),
            (
                "Profile 1",
                "Login Data For Account",
                &[("https://b.test/", "bo", encrypt("two"), 0, 1)],
            ),
        ]);
        let found = read_passwords(Source::Chrome, home.path(), &Fixed);
        let found = found.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            summary(&found),
            [
                ("https://a.test/".into(), "ann".into(), "one".into()),
                ("https://b.test/".into(), "bo".into(), "two".into()),
            ]
        );
        assert_eq!(found.unreadable, 0);
    }

    #[test]
    fn skips_never_save_duplicates_and_counts_unreadable_rows() {
        let home = chrome_home(&[(
            "Default",
            "Login Data",
            &[
                ("https://a.test/", "ann", encrypt("newer"), 0, 2),
                ("https://a.test/", "ann", encrypt("older"), 0, 1),
                ("https://never.test/", "", encrypt("x"), 1, 1),
                (
                    "https://bad.test/",
                    "cy",
                    b"v10garbage-garbage".to_vec(),
                    0,
                    1,
                ),
                ("https://empty.test/", "di", Vec::new(), 0, 1),
            ],
        )]);
        let found = read_passwords(Source::Chrome, home.path(), &Fixed);
        let found = found.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            summary(&found),
            [("https://a.test/".into(), "ann".into(), "newer".into())]
        );
        assert_eq!(found.unreadable, 1);
    }

    #[test]
    fn a_denied_prompt_is_its_own_error() {
        let home = chrome_home(&[(
            "Default",
            "Login Data",
            &[("https://a.test/", "ann", encrypt("one"), 0, 1)],
        )]);
        let denied = read_passwords(Source::Chrome, home.path(), &Denied);
        assert!(matches!(
            denied,
            Err(ImportError::KeychainDenied(Source::Chrome))
        ));
    }

    #[test]
    fn asks_for_no_secret_when_nothing_is_saved() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert!(fs::create_dir_all(Source::Chrome.data_dir(home.path()).join("Default")).is_ok());
        let found = read_passwords(Source::Chrome, home.path(), &Denied);
        assert!(found.is_ok_and(|f| f.passwords.is_empty()));
    }

    #[test]
    fn the_copy_used_last_wins_across_stores_and_profiles() {
        let home = chrome_home(&[
            (
                "Default",
                "Login Data",
                &[("https://a.test/", "ann", encrypt("older"), 0, 5)],
            ),
            (
                "Default",
                "Login Data For Account",
                &[("https://a.test/", "ann", encrypt("newest"), 0, 9)],
            ),
            (
                "Profile 1",
                "Login Data",
                &[("https://a.test/", "ann", encrypt("oldest"), 0, 1)],
            ),
        ]);
        let found = read_passwords(Source::Chrome, home.path(), &Fixed);
        let found = found.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            summary(&found),
            [("https://a.test/".into(), "ann".into(), "newest".into())]
        );
    }

    #[test]
    fn a_damaged_row_is_counted_and_the_rest_comes_across() {
        let home = chrome_home(&[(
            "Default",
            "Login Data",
            &[("https://a.test/", "ann", encrypt("one"), 0, 1)],
        )]);
        let db = Source::Chrome
            .data_dir(home.path())
            .join("Default/Login Data");
        let conn = Connection::open(db).unwrap_or_else(|e| panic!("{e}"));
        // A username that is not UTF-8, and a password column holding a number.
        let added = conn.execute(
            "INSERT INTO logins VALUES ('https://b.test/', 'https://b.test/', CAST(x'ff00fe' AS TEXT), ?1, 0, 9, 0), \
             ('https://c.test/', 'https://c.test/', 'cy', 12345, 0, 9, 0)",
            rusqlite::params![encrypt("two")],
        );
        assert!(added.is_ok(), "{added:?}");
        drop(conn);
        let found = read_passwords(Source::Chrome, home.path(), &Fixed);
        let found = found.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            summary(&found),
            [("https://a.test/".into(), "ann".into(), "one".into())]
        );
        assert_eq!(found.unreadable, 2);
    }

    #[test]
    fn leaves_http_sign_ins_behind() {
        let home = chrome_home(&[(
            "Default",
            "Login Data",
            &[("https://a.test/", "ann", encrypt("one"), 0, 1)],
        )]);
        let db = Source::Chrome
            .data_dir(home.path())
            .join("Default/Login Data");
        let conn = Connection::open(db).unwrap_or_else(|e| panic!("{e}"));
        let added = conn.execute(
            "INSERT INTO logins VALUES ('https://a.test/', 'https://a.test/router', 'admin', ?1, 0, 9, 1)",
            rusqlite::params![encrypt("basic")],
        );
        assert!(added.is_ok(), "{added:?}");
        drop(conn);
        let found = read_passwords(Source::Chrome, home.path(), &Fixed);
        let found = found.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            summary(&found),
            [("https://a.test/".into(), "ann".into(), "one".into())]
        );
    }
}
