//! A quick check that a download is a CRX3 file, before it is kept.
//!
//! Chromium checks the signature when it installs the file. This only stops an
//! error page or a cut-off download from being kept as an extension.

use crate::ExtensionsError;

/// The magic number every CRX file starts with.
const MAGIC: &[u8; 4] = b"Cr24";
/// The CRX format version Chromium installs.
const VERSION: u32 = 3;
/// Magic, version and header length.
const HEAD: usize = 12;

/// Largest CRX tandem downloads. uBlock Origin Lite, with its filter lists, is
/// well under this.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Checks that `bytes` start like a CRX3 file whose header fits inside it.
///
/// # Errors
///
/// [`ExtensionsError::BadCrx`] naming what is wrong.
pub fn check(bytes: &[u8]) -> Result<(), ExtensionsError> {
    if bytes.len() < HEAD {
        return Err(ExtensionsError::BadCrx("too short"));
    }
    if &bytes[..4] != MAGIC {
        return Err(ExtensionsError::BadCrx("wrong magic number"));
    }
    if word(bytes, 4) != VERSION {
        return Err(ExtensionsError::BadCrx("not crx version 3"));
    }
    let header = usize::try_from(word(bytes, 8)).unwrap_or(usize::MAX);
    if header >= bytes.len() - HEAD {
        return Err(ExtensionsError::BadCrx("header runs past the end"));
    }
    Ok(())
}

/// The little-endian `u32` at `at`. The caller checked the length.
fn word(bytes: &[u8], at: usize) -> u32 {
    let mut four = [0u8; 4];
    four.copy_from_slice(&bytes[at..at + 4]);
    u32::from_le_bytes(four)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crx(version: u32, header: u32, rest: usize) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(version.to_le_bytes());
        bytes.extend(header.to_le_bytes());
        bytes.extend(std::iter::repeat_n(0u8, rest));
        bytes
    }

    #[test]
    fn takes_a_crx3_file() {
        assert!(check(&crx(3, 10, 100)).is_ok());
    }

    #[test]
    fn refuses_what_is_not_one() {
        assert!(check(b"<html>").is_err());
        assert!(check(&crx(2, 10, 100)).is_err());
        assert!(check(&crx(3, 100, 100)).is_err());
        let mut page = crx(3, 10, 100);
        page[0] = b'<';
        assert!(check(&page).is_err());
    }
}
