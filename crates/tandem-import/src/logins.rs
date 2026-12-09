//! Which browsers hold saved passwords, and how many. See ADR 0019.
//!
//! This only counts. It never reads a username, a password or a site, and it never
//! touches the Keychain. The setup step uses the count to offer the guided move into
//! the Passwords app, and to skip the step for browsers with nothing saved.
//!
//! - Chromium browsers keep one `Login Data` database per profile, plus `Login Data For
//!   Account` for passwords saved to the Google account. Both are counted.
//! - Zen and Firefox keep `logins.json` per profile.
//! - Safari's passwords already live in iCloud Keychain, so Safari is never listed.
//!
//! Chromium databases are opened read only and `immutable`, in place. Nothing is
//! copied, so no encrypted password ever lands in tandem's folders. A browser writing
//! at the same moment can make the read fail. That is reported, never retried.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::{ImportError, Source};

/// The Chromium databases that hold saved passwords, per profile.
pub(crate) const CHROMIUM_DBS: [&str; 2] = ["Login Data", "Login Data For Account"];

/// Saved passwords found in one browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedLogins {
    /// The browser.
    pub source: Source,
    /// Saved passwords across every profile. "Never save" entries are left out.
    pub passwords: usize,
    /// How many profiles hold at least one.
    pub profiles: usize,
}

/// Counts the passwords `source` has saved, for the home folder `home`.
///
/// Returns `None` for Safari, for a browser that is not installed, and for one with
/// nothing saved.
///
/// # Errors
///
/// [`ImportError::NeedsFullDiskAccess`] when macOS blocks access, and
/// [`ImportError::Logins`] when a password store cannot be read.
pub fn saved_logins(source: Source, home: &Path) -> Result<Option<SavedLogins>, ImportError> {
    if source == Source::Safari || !source.is_present(home) {
        return Ok(None);
    }
    let dir = source.data_dir(home);
    let mut found = SavedLogins {
        source,
        passwords: 0,
        profiles: 0,
    };
    for profile in profiles(source, &dir)? {
        let count = match source {
            Source::Zen | Source::Firefox => count_firefox(source, &profile)?,
            _ => {
                let mut sum = 0;
                for name in CHROMIUM_DBS {
                    let db = profile.join(name);
                    if db.exists() {
                        sum += count_chromium(source, &db)?;
                    }
                }
                sum
            }
        };
        if count > 0 {
            found.passwords += count;
            found.profiles += 1;
        }
    }
    Ok((found.passwords > 0).then_some(found))
}

/// Every browser on this Mac with saved passwords, in [`Source::ALL`] order. A browser
/// whose store cannot be read is logged and left out.
#[must_use]
pub fn browsers_with_saved_logins(home: &Path) -> Vec<SavedLogins> {
    Source::ALL
        .into_iter()
        .filter_map(|source| match saved_logins(source, home) {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(browser = source.key(), %error, "saved passwords not counted");
                None
            }
        })
        .collect()
}

/// Profile folders that may hold passwords. Chromium: `Default` and `Profile N`.
/// Firefox and Zen: every folder under `Profiles`.
pub(crate) fn profiles(source: Source, dir: &Path) -> Result<Vec<PathBuf>, ImportError> {
    let entries = fs::read_dir(dir).map_err(|e| source.io_error(dir, e))?;
    let firefox = matches!(source, Source::Zen | Source::Firefox);
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if firefox {
                p.join("logins.json").exists()
            } else {
                (name == "Default" || name.starts_with("Profile "))
                    && CHROMIUM_DBS.iter().any(|db| p.join(db).exists())
            }
        })
        .collect();
    found.sort();
    Ok(found)
}

/// Counts rows in a Chromium `logins` table, opened in place and read only.
fn count_chromium(source: Source, db: &Path) -> Result<usize, ImportError> {
    // Opening the file first turns a macOS privacy block into the usual error.
    fs::File::open(db).map_err(|e| source.io_error(db, e))?;
    let err = |source| ImportError::Logins {
        path: db.to_owned(),
        reason: format!("{source}"),
    };
    // `immutable` skips locking, so a running browser's exclusive lock does not get in
    // the way, and SQLite never writes a journal next to the browser's file.
    let uri = format!("file:{}?immutable=1", uri_path(db));
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(uri, flags).map_err(err)?;
    let count = |sql: &str| conn.query_row(sql, [], |row| row.get::<_, i64>(0));
    let rows = count("SELECT COUNT(*) FROM logins WHERE blacklisted_by_user = 0")
        .or_else(|_| count("SELECT COUNT(*) FROM logins"))
        .map_err(err)?;
    Ok(usize::try_from(rows).unwrap_or(0))
}

#[derive(Deserialize)]
struct LoginsJson {
    #[serde(default)]
    logins: Vec<IgnoredAny>,
}

/// Counts entries in Firefox's `logins.json`. Each entry is skipped unread.
fn count_firefox(source: Source, profile: &Path) -> Result<usize, ImportError> {
    let path = profile.join("logins.json");
    let bytes = fs::read(&path).map_err(|e| source.io_error(&path, e))?;
    let file: LoginsJson = serde_json::from_slice(&bytes).map_err(|e| ImportError::Logins {
        path: path.clone(),
        reason: e.to_string(),
    })?;
    Ok(file.logins.len())
}

/// Percent-encodes a path for a SQLite `file:` URI.
pub(crate) fn uri_path(path: &Path) -> String {
    let mut out = String::new();
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(char::from(*byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login_db(path: &Path, saved: usize, never: usize) {
        let conn = Connection::open(path).unwrap_or_else(|e| panic!("{e}"));
        let created = conn.execute_batch(
            "CREATE TABLE logins (origin_url TEXT, username_value TEXT, \
               password_value BLOB, blacklisted_by_user INTEGER);",
        );
        assert!(created.is_ok(), "{created:?}");
        for i in 0..saved + never {
            let flag = i64::from(i >= saved);
            let inserted = conn.execute(
                "INSERT INTO logins VALUES ('https://a.test/', 'me', x'763130', ?1)",
                [flag],
            );
            assert!(inserted.is_ok(), "{inserted:?}");
        }
    }

    fn mkdir(path: &Path) {
        assert!(fs::create_dir_all(path).is_ok());
    }

    #[test]
    fn counts_both_chromium_stores_in_every_profile() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        // The real folder has a space in it, which the URI must encode.
        let dir = Source::Chrome.data_dir(home.path());
        for profile in ["Default", "Profile 1", "Profile 2", "System Profile"] {
            mkdir(&dir.join(profile));
        }
        login_db(&dir.join("Default/Login Data"), 3, 2);
        login_db(&dir.join("Default/Login Data For Account"), 4, 0);
        login_db(&dir.join("Profile 1/Login Data"), 0, 5);
        login_db(&dir.join("Profile 2/Login Data For Account"), 1, 0);
        login_db(&dir.join("System Profile/Login Data"), 9, 0);

        let found = saved_logins(Source::Chrome, home.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            found,
            Some(SavedLogins {
                source: Source::Chrome,
                passwords: 8,
                profiles: 2,
            })
        );
        // Opened in place, read only: no journal or copy appears next to the file.
        let names: Vec<_> = fs::read_dir(dir.join("Default"))
            .unwrap_or_else(|e| panic!("{e}"))
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
    }

    #[test]
    fn nothing_saved_is_none() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(saved_logins(Source::Brave, home.path()).ok(), Some(None));
        let dir = Source::Brave.data_dir(home.path()).join("Default");
        mkdir(&dir);
        login_db(&dir.join("Login Data"), 0, 1);
        assert_eq!(saved_logins(Source::Brave, home.path()).ok(), Some(None));
        mkdir(&home.path().join("Library/Safari"));
        assert_eq!(saved_logins(Source::Safari, home.path()).ok(), Some(None));
    }

    #[test]
    fn counts_firefox_logins_without_reading_them() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Source::Firefox.data_dir(home.path());
        mkdir(&dir.join("abc.default-release"));
        mkdir(&dir.join("def.other"));
        let json = r#"{"nextId": 3, "logins": [
            {"hostname": "https://a.test", "encryptedUsername": "x", "encryptedPassword": "y"},
            {"hostname": "https://b.test", "encryptedUsername": "x", "encryptedPassword": "y"}
        ], "version": 3}"#;
        assert!(fs::write(dir.join("abc.default-release/logins.json"), json).is_ok());
        let found = saved_logins(Source::Firefox, home.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(found.map(|f| (f.passwords, f.profiles)), Some((2, 1)));
    }

    #[test]
    fn damaged_store_is_an_error_and_skipped_in_the_list() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Source::Arc.data_dir(home.path()).join("Default");
        mkdir(&dir);
        assert!(fs::write(dir.join("Login Data"), b"not a database").is_ok());
        assert!(matches!(
            saved_logins(Source::Arc, home.path()),
            Err(ImportError::Logins { .. })
        ));
        assert!(browsers_with_saved_logins(home.path()).is_empty());
    }

    #[test]
    fn uri_paths_are_encoded() {
        assert_eq!(
            uri_path(Path::new("/Users/me/Application Support/Login Data?#%")),
            "/Users/me/Application%20Support/Login%20Data%3F%23%25"
        );
    }
}
