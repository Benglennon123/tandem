//! Reads an agent download as text for `read_download`, up to [`MAX_TEXT_BYTES`].

use std::io::Read;
use std::path::Path;

/// Most bytes of text `read_download` returns.
pub const MAX_TEXT_BYTES: usize = 64 * 1024;

/// How far into a file to look for signs that it is binary.
const SNIFF_BYTES: usize = 8 * 1024;

/// A download read as text.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct DownloadText {
    /// The text, cut at [`MAX_TEXT_BYTES`] on a character boundary.
    pub text: String,
    /// The file's full size in bytes.
    pub bytes: u64,
    /// True if the file is longer than `text`.
    pub truncated: bool,
}

/// Why a download could not be read as text.
#[derive(Debug)]
pub(crate) enum TextError {
    /// The file holds binary data, such as a PDF or an image.
    Binary {
        /// The file's size in bytes.
        bytes: u64,
    },
    /// The file could not be opened or read.
    Io(std::io::Error),
}

/// Reads the file at `path` as text. Reads at most [`MAX_TEXT_BYTES`] plus a few bytes.
pub(crate) fn read_text(path: &Path) -> Result<DownloadText, TextError> {
    let file = std::fs::File::open(path).map_err(TextError::Io)?;
    let bytes = file.metadata().map_err(TextError::Io)?.len();
    let mut head = Vec::with_capacity(MAX_TEXT_BYTES.min(usize::try_from(bytes).unwrap_or(0)));
    // A few bytes past the cap, so a character cut at the cap still decodes.
    file.take(MAX_TEXT_BYTES as u64 + 3)
        .read_to_end(&mut head)
        .map_err(TextError::Io)?;
    decode(&head, bytes)
}

/// Turns the start of a file into text, or says it is binary.
///
/// A NUL byte near the start means binary. So do invalid UTF-8 sequences in more
/// than one in a hundred characters. A few are replaced, as a text file in another
/// encoding often has some.
pub(crate) fn decode(head: &[u8], bytes: u64) -> Result<DownloadText, TextError> {
    let bom = if head.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    let head = &head[bom..];
    if head[..head.len().min(SNIFF_BYTES)].contains(&0) {
        return Err(TextError::Binary { bytes });
    }
    let cut = &head[..head.len().min(MAX_TEXT_BYTES)];
    let mut used = cut.len();
    let text = match std::str::from_utf8(cut) {
        Ok(text) => text.to_owned(),
        // Only the cut split a character: drop its first bytes.
        Err(e) if e.error_len().is_none() => {
            used = e.valid_up_to();
            String::from_utf8_lossy(&cut[..used]).into_owned()
        }
        Err(_) => {
            let text = String::from_utf8_lossy(cut);
            let bad = text
                .chars()
                .filter(|&c| c == char::REPLACEMENT_CHARACTER)
                .count();
            if bad * 100 > text.chars().count() {
                return Err(TextError::Binary { bytes });
            }
            text.into_owned()
        }
    };
    let truncated = ((bom + used) as u64) < bytes;
    Ok(DownloadText {
        text,
        bytes,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(head: &[u8]) -> DownloadText {
        decode(head, head.len() as u64).unwrap()
    }

    #[test]
    fn a_small_text_file_comes_back_whole() {
        let t = text(b"name,qty\nwidget,3\n");
        assert_eq!(t.text, "name,qty\nwidget,3\n");
        assert_eq!(t.bytes, 18);
        assert!(!t.truncated);
    }

    #[test]
    fn a_byte_order_mark_is_dropped() {
        let t = text(b"\xEF\xBB\xBFhello");
        assert_eq!(t.text, "hello");
        assert!(!t.truncated);
    }

    #[test]
    fn a_long_file_is_cut_at_the_cap() {
        let body = "a".repeat(MAX_TEXT_BYTES + 3);
        let t = decode(body.as_bytes(), 1_000_000).unwrap();
        assert_eq!(t.text.len(), MAX_TEXT_BYTES);
        assert_eq!(t.bytes, 1_000_000);
        assert!(t.truncated);
    }

    #[test]
    fn the_cut_never_splits_a_character() {
        // "é" is two bytes, so the cap falls inside the last one.
        let mut body = "a".repeat(MAX_TEXT_BYTES - 1).into_bytes();
        body.extend_from_slice("éé".as_bytes());
        let t = decode(&body, body.len() as u64).unwrap();
        assert_eq!(t.text.len(), MAX_TEXT_BYTES - 1);
        assert!(t.text.chars().all(|c| c == 'a'));
        assert!(t.truncated);
    }

    #[test]
    fn a_nul_byte_means_binary() {
        let err = decode(b"%PDF-1.7\n\0\x01\x02", 120_000).unwrap_err();
        assert!(matches!(err, TextError::Binary { bytes: 120_000 }));
    }

    #[test]
    fn mostly_invalid_utf8_means_binary() {
        let png = [0x89, b'P', b'N', b'G', 0xFF, 0xFE, 0xFA, 0xC3, 0x28, 0xA0];
        assert!(matches!(decode(&png, 10), Err(TextError::Binary { .. })));
    }

    #[test]
    fn a_stray_latin1_byte_is_replaced() {
        let mut body = b"caf\xE9 ".to_vec();
        body.extend_from_slice("x".repeat(200).as_bytes());
        let t = text(&body);
        assert!(t.text.starts_with("caf\u{FFFD} x"));
    }

    #[test]
    fn reads_a_file_from_disk() {
        let dir = std::env::temp_dir().join(format!("tandem-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("report.csv");
        std::fs::write(&path, "id,total\n1,9.50\n").unwrap();
        let t = read_text(&path).unwrap();
        assert_eq!(t.text, "id,total\n1,9.50\n");
        assert!(matches!(
            read_text(&dir.join("missing.csv")),
            Err(TextError::Io(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
