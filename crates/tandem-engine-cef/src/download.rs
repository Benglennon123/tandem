//! Where downloads go and what they are called.
//!
//! Plain functions and data, no CEF. The CEF download handler uses them to pick a
//! path in `~/Downloads` without asking, and to report progress to the app.

use std::path::{Path, PathBuf};

/// Longest file name macOS allows, in bytes.
const MAX_NAME_BYTES: usize = 255;

/// Name used when neither the server nor the URL suggests one.
const FALLBACK_NAME: &str = "download";

/// Extensions kept whole when a name gets a number, so `a.tar.gz` becomes `a-2.tar.gz`.
const DOUBLE_EXTENSIONS: [&str; 4] = [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst"];

/// Where a download stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    /// Bytes are still arriving.
    InProgress,
    /// The file is complete on disk.
    Complete,
    /// The human or an agent cancelled it.
    Cancelled,
    /// The network or the disk failed.
    Failed,
}

impl DownloadState {
    /// True once the download will not change again.
    #[must_use]
    pub fn is_finished(self) -> bool {
        self != Self::InProgress
    }
}

/// One progress report for a download. Plain data, safe to send between threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadReport {
    /// CEF's ID for the download. Unique while the app runs.
    pub id: u32,
    /// The URL the file came from, after redirects.
    pub url: String,
    /// Where the file is saved.
    pub path: PathBuf,
    /// Bytes received so far.
    pub received: u64,
    /// Full size in bytes, if the server said.
    pub total: Option<u64>,
    /// Where it stands.
    pub state: DownloadState,
}

/// The folder downloads are saved to: `~/Downloads`, else the system temp dir.
#[must_use]
pub fn downloads_dir() -> PathBuf {
    std::env::var_os("HOME").map_or_else(std::env::temp_dir, |home| {
        PathBuf::from(home).join("Downloads")
    })
}

/// A file name that is safe to create in the downloads folder.
///
/// Uses `suggested`, else the last segment of `url`, else `download`. Drops path
/// separators, control characters and leading dots, so a name can never leave the
/// folder or hide itself.
#[must_use]
pub fn safe_file_name(suggested: &str, url: &str) -> String {
    let from_url = url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut s| s.next_back().map(str::to_owned))
        })
        .map(|s| percent_decode(&s))
        .unwrap_or_default();
    [suggested, from_url.as_str()]
        .into_iter()
        .map(clean)
        .find(|name| !name.is_empty())
        .map_or_else(|| FALLBACK_NAME.to_owned(), |name| truncate(&name))
}

/// The first path in `dir` for `name` that is not `taken`: `name`, then `name-2`,
/// `name-3` and so on, before the extension.
#[must_use]
pub fn unique_path(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = split_extension(name);
    (2u32..)
        .map(|n| dir.join(format!("{stem}-{n}{ext}")))
        .find(|p| !taken(p))
        .unwrap_or(first)
}

/// Splits `name` into stem and extension, keeping `.tar.gz` and the like whole.
/// A leading dot alone is not an extension.
fn split_extension(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    if let Some(ext) = DOUBLE_EXTENSIONS.iter().find(|e| lower.ends_with(*e))
        && name.len() > ext.len()
    {
        return name.split_at(name.len() - ext.len());
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// Removes everything that could make a name unsafe or invisible.
fn clean(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    replaced
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .trim()
        .to_owned()
}

/// Shortens `name` to the file system limit, keeping its extension.
fn truncate(name: &str) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name.to_owned();
    }
    let (stem, ext) = split_extension(name);
    let ext = if ext.len() < MAX_NAME_BYTES / 2 {
        ext
    } else {
        ""
    };
    let mut end = MAX_NAME_BYTES - ext.len();
    while !stem.is_char_boundary(end.min(stem.len())) {
        end -= 1;
    }
    format!("{}{ext}", &stem[..end.min(stem.len())])
}

/// Decodes `%XX` escapes in a URL segment. Invalid UTF-8 keeps the raw segment.
fn percent_decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| segment.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_plain_suggested_name() {
        assert_eq!(
            safe_file_name("report.pdf", "https://a.test/x"),
            "report.pdf"
        );
    }

    #[test]
    fn falls_back_to_the_url_then_a_default() {
        assert_eq!(
            safe_file_name("", "https://a.test/files/My%20Notes.txt?x=1"),
            "My Notes.txt"
        );
        assert_eq!(safe_file_name("", "https://a.test/"), "download");
        assert_eq!(safe_file_name("  ", "data:text/plain,hi"), "download");
    }

    #[test]
    fn names_cannot_escape_or_hide() {
        assert_eq!(safe_file_name("../../etc/passwd", ""), "_.._etc_passwd");
        assert_eq!(safe_file_name(".bashrc", ""), "bashrc");
        assert_eq!(safe_file_name("a\u{0}b\nc.txt", ""), "a b c.txt");
        assert_eq!(safe_file_name("trail. . ", ""), "trail");
    }

    #[test]
    fn long_names_keep_their_extension() {
        let long = format!("{}.zip", "é".repeat(200));
        let name = safe_file_name(&long, "");
        assert!(name.len() <= MAX_NAME_BYTES);
        assert!(name.ends_with(".zip"));
    }

    #[test]
    fn unique_path_numbers_before_the_extension() {
        let dir = Path::new("/d");
        let taken = |p: &Path| {
            ["/d/a.pdf", "/d/a-2.pdf", "/d/x.tar.gz", "/d/README"]
                .contains(&p.to_str().unwrap_or(""))
        };
        assert_eq!(unique_path(dir, "b.pdf", taken), Path::new("/d/b.pdf"));
        assert_eq!(unique_path(dir, "a.pdf", taken), Path::new("/d/a-3.pdf"));
        assert_eq!(
            unique_path(dir, "x.tar.gz", taken),
            Path::new("/d/x-2.tar.gz")
        );
        assert_eq!(unique_path(dir, "README", taken), Path::new("/d/README-2"));
    }

    #[test]
    fn finished_states() {
        assert!(!DownloadState::InProgress.is_finished());
        assert!(DownloadState::Complete.is_finished());
        assert!(DownloadState::Cancelled.is_finished());
        assert!(DownloadState::Failed.is_finished());
    }
}
