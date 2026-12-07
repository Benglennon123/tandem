//! Saved passwords read from another browser and decrypted, for the import into
//! tandem's own Chromium password store. See ADR 0070.
//!
//! Chromium browsers only for now: Chrome, Arc and Brave. Firefox and Zen need NSS
//! decryption and come later. Safari's passwords already live in iCloud Keychain.
//!
//! Every password stays in a [`Zeroizing`] buffer, wiped when dropped. Nothing here
//! logs, writes or sends one. Stores are opened read only and `immutable`, in place,
//! as the count in `logins` does.

mod keychain;
mod os_crypt;

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use zeroize::Zeroizing;

use crate::logins::{CHROMIUM_DBS, profiles, uri_path};
use crate::{ImportError, Source};
pub use keychain::{Keychain, SafeStorage};
use os_crypt::Key;

/// One saved login, password included.
pub struct SavedPassword {
    /// The page the login was saved on.
    pub url: String,
    /// Chromium's signon realm: the origin the login belongs to, such as
    /// `https://example.com/`.
    pub signon_realm: String,
    /// The username, which may be empty.
    pub username: String,
    /// The password. Wiped when dropped.
    pub password: Zeroizing<String>,
}

impl fmt::Debug for SavedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedPassword")
            .field("signon_realm", &self.signon_realm)
            .field("password", &"<hidden>")
            .finish_non_exhaustive()
    }
}

/// What a password import read from one browser.
#[derive(Debug, Default)]
pub struct PasswordImport {
    /// The logins, without duplicates across profiles and stores.
    pub passwords: Vec<SavedPassword>,
    /// Rows that did not decrypt. Counted, never logged.
    pub unreadable: usize,
}

/// Whether tandem can import `source`'s passwords yet.
#[must_use]
pub fn can_import_passwords(source: Source) -> bool {
    keychain::item(source).is_some()
}

/// Reads and decrypts every saved password `source` holds, for the home folder `home`.
/// Asks `storage` for the browser's secret once, which shows the macOS prompt when
/// `storage` is the real [`Keychain`].
///
/// # Errors
///
/// [`ImportError::PasswordsUnsupported`] for a browser not yet supported,
/// [`ImportError::NotFound`] when it is not installed, the [`SafeStorage`] errors, and
/// [`ImportError::Logins`] when a store cannot be read.
pub fn read_passwords(
    source: Source,
    home: &Path,
    storage: &dyn SafeStorage,
) -> Result<PasswordImport, ImportError> {
    if !can_import_passwords(source) {
        return Err(ImportError::PasswordsUnsupported(source));
    }
    if !source.is_present(home) {
        return Err(ImportError::NotFound(source));
    }
    let dbs: Vec<_> = profiles(source, &source.data_dir(home))?
        .into_iter()
        .flat_map(|profile| CHROMIUM_DBS.map(|name| profile.join(name)))
        .filter(|db| db.exists())
        .collect();
    let mut found = PasswordImport::default();
    if dbs.is_empty() {
        return Ok(found);
    }
    let key = Key::derive(&storage.secret(source)?);
    let mut seen = HashSet::new();
    for db in dbs {
        read_db(source, &db, &key, &mut seen, &mut found)?;
    }
    tracing::info!(
        browser = source.key(),
        passwords = found.passwords.len(),
        unreadable = found.unreadable,
        "read saved passwords"
    );
    Ok(found)
}

/// One row of a Chromium `logins` table, before decryption.
struct Row {
    url: String,
    signon_realm: String,
    username: String,
    value: Vec<u8>,
}

/// Reads one Chromium store into `found`, skipping logins already seen.
fn read_db(
    source: Source,
    db: &Path,
    key: &Key,
    seen: &mut HashSet<(String, String)>,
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
    // "Never save" entries and federated sign-ins hold no password.
    let mut stmt = conn
        .prepare(
            "SELECT origin_url, signon_realm, username_value, password_value FROM logins \
             WHERE blacklisted_by_user = 0 AND length(password_value) > 0 \
             ORDER BY date_last_used DESC",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Row {
                url: row.get(0)?,
                signon_realm: row.get(1)?,
                username: row.get(2)?,
                value: row.get(3)?,
            })
        })
        .map_err(err)?;
    for row in rows {
        let row = row.map_err(err)?;
        let Some(password) = os_crypt::decrypt(key, &row.value) else {
            found.unreadable += 1;
            continue;
        };
        if password.is_empty() || !seen.insert((row.signon_realm.clone(), row.username.clone())) {
            continue;
        }
        found.passwords.push(SavedPassword {
            url: row.url,
            signon_realm: row.signon_realm,
            username: row.username,
            password,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};

    use super::*;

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
               password_value BLOB, blacklisted_by_user INTEGER, date_last_used INTEGER);",
        );
        assert!(made.is_ok(), "{made:?}");
        for (realm, user, value, never, used) in logins {
            let added = conn.execute(
                "INSERT INTO logins VALUES (?1, ?1, ?2, ?3, ?4, ?5)",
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
            .map(|p| {
                (
                    p.signon_realm.clone(),
                    p.username.clone(),
                    p.password.to_string(),
                )
            })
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
    fn only_chromium_browsers_for_now() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for source in [Source::Safari, Source::Firefox, Source::Zen] {
            assert!(!can_import_passwords(source));
            let refused = read_passwords(source, home.path(), &Fixed);
            assert!(matches!(refused, Err(ImportError::PasswordsUnsupported(s)) if s == source));
        }
    }

    #[test]
    fn debug_never_shows_the_password() {
        let login = SavedPassword {
            url: "https://a.test/login".into(),
            signon_realm: "https://a.test/".into(),
            username: "ann".into(),
            password: Zeroizing::new("hunter2".into()),
        };
        assert!(!format!("{login:?}").contains("hunter2"));
    }
}
