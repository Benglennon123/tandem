//! One-time import of bookmarks and history from Safari, Chrome, Arc, Brave, Zen and
//! Firefox on this Mac.
//!
//! This crate reads other browsers' files and writes what it found into the tandem
//! profile, one versioned JSON file per browser at `<profile>/import/<browser>.json`.
//! [`merge_saved`] then merges those files into tandem's history, where the command
//! bar finds them. It holds no UI.
//!
//! - Safari keeps its data in `~/Library/Safari`, which macOS protects. Reading it
//!   needs Full Disk Access. Without it, [`ImportError::NeedsFullDiskAccess`] is
//!   returned so the UI can explain.
//! - Chrome, Arc and Brave keep one folder per profile under their `Application Support`
//!   data folders. Every profile is read and merged. Arc also keeps its sidebar spaces,
//!   pinned tabs and folders in `StorableSidebar.json` next to `User Data`.
//! - Zen and Firefox keep `places.sqlite` in each profile folder under `Profiles`.
//!   Zen also keeps its workspaces, pinned tabs, folders and Essentials in each
//!   profile's session files.
//! - Arc's and Zen's sidebars also come back as an [`ImportedSidebar`], so tandem
//!   can make the same spaces and Essentials.
//!
//! History databases are copied before they are read, so a running browser holding a
//! lock is not a problem and its files are never written to.
//!
//! Cookies are not imported. Chrome encrypts them with a key in the login Keychain that
//! belongs to Chrome, and Safari's are in the same protected folder. Reading another
//! app's secrets is not something tandem does quietly.
//!
//! Saved passwords are imported only when the human asks, with [`read_passwords`]. It
//! decrypts them in memory for tandem's password store and writes nothing. A Chromium
//! browser's need its key from the login Keychain, which shows the macOS prompt. Zen's
//! and Firefox's need only the profile's own files. [`saved_logins`]
//! only counts them, for the guided move of

mod arc;
mod chrome;
mod firefox;
mod logins;
mod merge;
mod passwords;
mod safari;
mod sidebar;
mod sqlite;
mod zen;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use logins::{SavedLogins, browsers_with_saved_logins, saved_logins};
pub use merge::merge_saved;
pub use passwords::{
    Keychain, PasswordImport, SafeStorage, SavedPassword, can_import_passwords,
    passwords_need_keychain, read_passwords,
};
pub use sidebar::{ImportedSidebar, ImportedSpace};

/// Format version of the files in `<profile>/import/`.
pub const VERSION: u32 = 1;

/// Most history entries kept per browser, newest first.
pub const MAX_HISTORY: usize = 50_000;

/// A browser to import from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Apple Safari.
    Safari,
    /// Google Chrome.
    Chrome,
    /// The Browser Company's Arc.
    Arc,
    /// Brave Browser.
    Brave,
    /// Zen Browser.
    Zen,
    /// Mozilla Firefox.
    Firefox,
}

impl Source {
    /// Every source, in the order the UI lists them.
    pub const ALL: [Self; 6] = [
        Self::Safari,
        Self::Chrome,
        Self::Arc,
        Self::Brave,
        Self::Zen,
        Self::Firefox,
    ];

    /// The browser's name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Safari => "Safari",
            Self::Chrome => "Chrome",
            Self::Arc => "Arc",
            Self::Brave => "Brave",
            Self::Zen => "Zen",
            Self::Firefox => "Firefox",
        }
    }

    /// A stable key, used for file names.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Safari => "safari",
            Self::Chrome => "chrome",
            Self::Arc => "arc",
            Self::Brave => "brave",
            Self::Zen => "zen",
            Self::Firefox => "firefox",
        }
    }

    /// The browser app's bundle identifier, which finds the app and its icon.
    #[must_use]
    pub fn bundle_id(self) -> &'static str {
        match self {
            Self::Safari => "com.apple.Safari",
            Self::Chrome => "com.google.Chrome",
            Self::Arc => "company.thebrowser.Browser",
            Self::Brave => "com.brave.Browser",
            Self::Zen => "app.zen-browser.zen",
            Self::Firefox => "org.mozilla.firefox",
        }
    }

    /// Where the browser keeps its data, under the home folder `home`.
    #[must_use]
    pub fn data_dir(self, home: &Path) -> PathBuf {
        match self {
            Self::Safari => home.join("Library/Safari"),
            Self::Chrome => home.join("Library/Application Support/Google/Chrome"),
            Self::Arc => home.join("Library/Application Support/Arc/User Data"),
            Self::Brave => home.join("Library/Application Support/BraveSoftware/Brave-Browser"),
            Self::Zen => home.join("Library/Application Support/zen/Profiles"),
            Self::Firefox => home.join("Library/Application Support/Firefox/Profiles"),
        }
    }

    /// The folder the human picks to let tandem read this browser: the browser's own
    /// folder in `Application Support`, which holds its data folder and, for Arc, its
    /// sidebar. Picking it grants access to everything inside.
    #[must_use]
    pub fn folder_dir(self, home: &Path) -> PathBuf {
        let support = home.join("Library/Application Support");
        match self {
            Self::Safari | Self::Chrome | Self::Brave => self.data_dir(home),
            Self::Arc => support.join("Arc"),
            Self::Zen => support.join("zen"),
            Self::Firefox => support.join("Firefox"),
        }
    }

    /// True when `chosen`, a folder the human picked, gives access to this browser's
    /// data: its data folder or a folder that holds it.
    ///
    /// On recent macOS, reading another app's data without the human picking its
    /// folder can be blocked. Picking the folder grants access to all inside it.
    #[must_use]
    pub fn is_covered_by(self, home: &Path, chosen: &Path) -> bool {
        let data = self.data_dir(home);
        chosen.starts_with(home) && data.starts_with(chosen)
    }

    /// True when the browser seems to be installed and used on this Mac.
    ///
    /// Safari's folder is protected, but its existence can be seen without access.
    #[must_use]
    pub fn is_present(self, home: &Path) -> bool {
        match self {
            Self::Arc => {
                self.data_dir(home).exists()
                    || home
                        .join("Library/Application Support/Arc/StorableSidebar.json")
                        .exists()
            }
            _ => self.data_dir(home).exists(),
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// One bookmark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    /// Its title. May be empty.
    pub title: String,
    /// Its URL.
    pub url: String,
    /// The folders it sits in, outermost first, such as `["Favorites", "Rust"]`.
    pub folder: Vec<String>,
}

/// One page from history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// The page's URL.
    pub url: String,
    /// The page's last known title. May be empty.
    pub title: String,
    /// How many times it was visited.
    pub visit_count: u32,
    /// The last visit, in seconds since the Unix epoch.
    pub last_visit_unix: i64,
}

/// Everything read from one browser.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Imported {
    /// Bookmarks, in the browser's order.
    pub bookmarks: Vec<Bookmark>,
    /// History, newest first.
    pub history: Vec<HistoryEntry>,
    /// The sidebar's spaces and tiles, from Arc and Zen. Its pages are in
    /// `bookmarks` too.
    #[serde(default, skip_serializing_if = "ImportedSidebar::is_empty")]
    pub sidebar: ImportedSidebar,
}

/// The file written to `<profile>/import/<browser>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportFile {
    /// Format version, [`VERSION`].
    pub version: u32,
    /// Where it came from.
    pub source: Source,
    /// When it was imported, in seconds since the Unix epoch.
    pub imported_at_unix: u64,
    /// What was imported.
    #[serde(flatten)]
    pub data: Imported,
}

/// Everything that can go wrong in `tandem-import`.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// macOS blocked access to the browser's data. Safari needs Full Disk Access.
    #[error("{0} needs Full Disk Access to import")]
    NeedsFullDiskAccess(Source),
    /// Nothing to import: the browser's data was not found.
    #[error("no {0} data found on this Mac")]
    NotFound(Source),
    /// A file could not be read or written.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: std::io::Error,
    },
    /// A bookmarks file could not be parsed.
    #[error("could not read bookmarks in {path}: {reason}")]
    Bookmarks {
        /// The file.
        path: PathBuf,
        /// Why.
        reason: String,
    },
    /// A session file, such as Zen's `zen-sessions.jsonlz4`, could not be read.
    #[error("could not read the session in {path}: {reason}")]
    Session {
        /// The file.
        path: PathBuf,
        /// Why.
        reason: String,
    },
    /// A history database could not be read.
    #[error("could not read history in {path}: {source}")]
    History {
        /// The database.
        path: PathBuf,
        /// The cause.
        source: rusqlite::Error,
    },
    /// A browser's password store could not be counted.
    #[error("could not count saved passwords in {path}: {reason}")]
    Logins {
        /// The store.
        path: PathBuf,
        /// Why.
        reason: String,
    },
    /// tandem does not import this browser's passwords.
    #[error("importing passwords from {0} is not supported")]
    PasswordsUnsupported(Source),
    /// A Firefox or Zen profile protects its saved passwords with a primary password,
    /// which tandem does not ask for.
    #[error("{0} protects its saved passwords with a primary password")]
    PrimaryPassword(Source),
    /// The human declined the macOS prompt for the browser's Safe Storage key.
    #[error("access to {0}'s saved passwords was not allowed")]
    KeychainDenied(Source),
    /// The browser has no Safe Storage key in the login keychain.
    #[error("{0} has no Safe Storage key in the keychain")]
    KeychainMissing(Source),
    /// The keychain could not be read.
    #[error("reading {browser}'s Safe Storage key failed with code {code}")]
    Keychain {
        /// The browser.
        browser: Source,
        /// The Keychain Services status code.
        code: i32,
    },
    /// tandem's history could not be written.
    #[error("writing history: {0}")]
    Store(#[from] tandem_history::HistoryError),
    /// The import file could not be encoded.
    #[error("encoding the import: {0}")]
    Encode(#[from] serde_json::Error),
}

impl Source {
    /// Maps an I/O error on one of this browser's files.
    fn io_error(self, path: &Path, source: std::io::Error) -> ImportError {
        if source.kind() == std::io::ErrorKind::PermissionDenied {
            tracing::warn!(
                browser = self.key(),
                path = %path.display(),
                error = %source,
                "macOS blocked reading another browser's data"
            );
            ImportError::NeedsFullDiskAccess(self)
        } else {
            ImportError::Io {
                path: path.to_owned(),
                source,
            }
        }
    }
}

/// Reads bookmarks and history from `source`, for the home folder `home`. Writes
/// nothing. Scratch copies of history databases go in `scratch`, and are removed.
///
/// # Errors
///
/// [`ImportError::NeedsFullDiskAccess`] when macOS blocks access,
/// [`ImportError::NotFound`] when there is nothing to import, and other variants when
/// a file is damaged.
pub fn read(source: Source, home: &Path, scratch: &Path) -> Result<Imported, ImportError> {
    let dir = source.data_dir(home);
    if !source.is_present(home) {
        return Err(ImportError::NotFound(source));
    }
    let mut data = match source {
        Source::Safari => safari::read(&dir, scratch)?,
        Source::Chrome | Source::Brave => chrome::read(source, &dir, scratch)?,
        Source::Arc => arc::read(&dir, scratch)?,
        Source::Zen | Source::Firefox => firefox::read(source, &dir, scratch)?,
    };
    data.bookmarks.retain(|b| is_web_url(&b.url));
    data.sidebar.retain(is_web_url);
    data.history.retain(|h| is_web_url(&h.url));
    data.history = merge_history(data.history);
    Ok(data)
}

/// Reads `source` and writes it to `<profile>/import/<browser>.json`, replacing any
/// earlier import from the same browser.
///
/// # Errors
///
/// As [`read`], plus [`ImportError::Io`] if the file cannot be written.
pub fn import(
    source: Source,
    home: &Path,
    profile: &Path,
    now_unix: u64,
) -> Result<Imported, ImportError> {
    let dir = profile.join("import");
    let scratch = dir.join(format!(".{}-scratch", source.key()));
    let data = read(source, home, &scratch);
    if let Err(error) = fs::remove_dir_all(&scratch)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not remove import scratch files");
    }
    let data = data?;
    let file = ImportFile {
        version: VERSION,
        source,
        imported_at_unix: now_unix,
        data,
    };
    let path = file_path(profile, source);
    let io = |source| ImportError::Io {
        path: path.clone(),
        source,
    };
    fs::create_dir_all(&dir).map_err(io)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec(&file)?).map_err(io)?;
    fs::rename(&tmp, &path).map_err(io)?;
    tracing::info!(
        source = source.key(),
        bookmarks = file.data.bookmarks.len(),
        history = file.data.history.len(),
        "imported"
    );
    Ok(file.data)
}

/// Where the import from `source` is stored in `profile`.
#[must_use]
pub fn file_path(profile: &Path, source: Source) -> PathBuf {
    profile
        .join("import")
        .join(format!("{}.json", source.key()))
}

/// Loads a stored import, if there is one with a version this build understands.
#[must_use]
pub fn load(profile: &Path, source: Source) -> Option<ImportFile> {
    let bytes = fs::read(file_path(profile, source)).ok()?;
    let file: ImportFile = serde_json::from_slice(&bytes).ok()?;
    (file.version == VERSION).then_some(file)
}

fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Merges entries for the same URL, keeps the newest title, and sorts newest first.
fn merge_history(entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    let mut by_url: HashMap<String, HistoryEntry> = HashMap::with_capacity(entries.len());
    for entry in entries {
        match by_url.get_mut(&entry.url) {
            Some(seen) => {
                seen.visit_count = seen.visit_count.saturating_add(entry.visit_count);
                if entry.last_visit_unix > seen.last_visit_unix {
                    seen.last_visit_unix = entry.last_visit_unix;
                    if !entry.title.is_empty() {
                        seen.title = entry.title;
                    }
                }
            }
            None => {
                by_url.insert(entry.url.clone(), entry);
            }
        }
    }
    let mut merged: Vec<_> = by_url.into_values().collect();
    merged.sort_by(|a, b| {
        b.last_visit_unix
            .cmp(&a.last_visit_unix)
            .then_with(|| a.url.cmp(&b.url))
    });
    merged.truncate(MAX_HISTORY);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, title: &str, count: u32, at: i64) -> HistoryEntry {
        HistoryEntry {
            url: url.to_owned(),
            title: title.to_owned(),
            visit_count: count,
            last_visit_unix: at,
        }
    }

    #[test]
    fn history_merges_by_url_newest_first() {
        let merged = merge_history(vec![
            entry("https://a.test/", "old", 2, 10),
            entry("https://b.test/", "b", 1, 20),
            entry("https://a.test/", "new", 3, 30),
        ]);
        assert_eq!(
            merged,
            vec![
                entry("https://a.test/", "new", 5, 30),
                entry("https://b.test/", "b", 1, 20),
            ]
        );
    }

    #[test]
    fn missing_browser_is_not_found() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let result = read(Source::Chrome, home.path(), &home.path().join("s"));
        assert!(matches!(result, Err(ImportError::NotFound(Source::Chrome))));
        assert!(!Source::Safari.is_present(home.path()));
    }

    #[test]
    fn the_data_folder_or_a_parent_covers_a_browser() {
        let home = Path::new("/Users/me");
        let chrome = home.join("Library/Application Support/Google/Chrome");
        let arc = home.join("Library/Application Support/Arc/User Data");
        let brave = home.join("Library/Application Support/BraveSoftware/Brave-Browser");
        let zen = home.join("Library/Application Support/zen/Profiles");
        let firefox = home.join("Library/Application Support/Firefox/Profiles");
        assert!(Source::Chrome.is_covered_by(home, &chrome));
        assert!(Source::Chrome.is_covered_by(home, &home.join("Library/Application Support")));
        assert!(Source::Arc.is_covered_by(home, &arc));
        assert!(Source::Arc.is_covered_by(home, &home.join("Library/Application Support/Arc")));
        assert!(Source::Brave.is_covered_by(home, &brave));
        assert!(Source::Zen.is_covered_by(home, &zen));
        assert!(Source::Firefox.is_covered_by(home, &firefox));
        assert!(Source::Safari.is_covered_by(home, &home.join("Library/Safari")));
        assert!(!Source::Chrome.is_covered_by(home, &chrome.join("Default")));
        assert!(!Source::Chrome.is_covered_by(home, &home.join("Library/Safari")));
        assert!(!Source::Safari.is_covered_by(home, &home.join("Documents")));
        assert!(!Source::Safari.is_covered_by(home, Path::new("/")));
        for source in Source::ALL {
            let folder = source.folder_dir(home);
            assert!(source.is_covered_by(home, &folder), "{source}");
            assert!(source.data_dir(home).starts_with(&folder), "{source}");
        }
    }

    #[test]
    fn permission_denied_means_full_disk_access() {
        let error = Source::Safari.io_error(
            Path::new("/x"),
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );
        assert!(matches!(
            error,
            ImportError::NeedsFullDiskAccess(Source::Safari)
        ));
    }
}
