//! Mozilla's LZ4 framing, used by `.jsonlz4` and `.baklz4` files: the magic
//! `mozLz40\0`, the decoded size as a little-endian `u32`, then one LZ4 block.

use std::path::Path;

use crate::ImportError;

/// The eight bytes every Mozilla LZ4 file starts with.
const MAGIC: &[u8; 8] = b"mozLz40\0";

/// Largest decoded size accepted, so a damaged header cannot ask for gigabytes.
const MAX_DECODED: usize = 256 * 1024 * 1024;

/// Decodes the bytes of a Mozilla LZ4 file read from `path`.
pub(super) fn decode(path: &Path, bytes: &[u8]) -> Result<Vec<u8>, ImportError> {
    let error = |reason: &str| ImportError::Session {
        path: path.to_owned(),
        reason: reason.to_owned(),
    };
    let rest = bytes
        .strip_prefix(MAGIC)
        .ok_or_else(|| error("not a Mozilla LZ4 file"))?;
    let (size, block) = rest
        .split_first_chunk::<4>()
        .ok_or_else(|| error("the file ends before its size"))?;
    let size = usize::try_from(u32::from_le_bytes(*size)).unwrap_or(usize::MAX);
    if size > MAX_DECODED {
        return Err(error("the decoded size is too large"));
    }
    lz4_flex::block::decompress(block, size).map_err(|e| error(&e.to_string()))
}

/// Encodes `json` as a Mozilla LZ4 file, for tests.
#[cfg(test)]
pub(crate) fn encode(json: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let size = u32::try_from(json.len()).unwrap_or_else(|e| panic!("{e}"));
    out.extend_from_slice(&size.to_le_bytes());
    out.extend(lz4_flex::block::compress(json));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let json = br#"{"spaces":[{"uuid":"a","name":"Work"}],"tabs":[]}"#;
        let decoded = decode(Path::new("x"), &encode(json)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, json);
    }

    #[test]
    fn rejects_other_files() {
        let path = Path::new("x");
        assert!(decode(path, b"{}").is_err());
        assert!(decode(path, b"mozLz40\0\x01").is_err(), "short size");
        let mut huge = MAGIC.to_vec();
        huge.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(path, &huge).is_err(), "too large");
        let mut wrong = encode(b"hello hello hello");
        wrong[8] = 1;
        assert!(decode(path, &wrong).is_err(), "block larger than its size");
    }
}
