//! One encrypted value from `logins.json`: NSS's "secret decoder ring" format.
//!
//! Base64 of `SEQUENCE { key ID, SEQUENCE { cipher, IV }, ciphertext }`. The cipher is
//! 3DES-CBC, or AES-256-CBC since Firefox 144. Pure: no files.

use base64::Engine;
use zeroize::Zeroizing;

use super::der::Reader;
use super::key4::Key;
use super::pbe::{AES_256_CBC, DES_EDE3_CBC, aes_256_cbc, des_ede3_cbc};

/// Decrypts with a key and an IV.
type Open = fn(&[u8], &[u8], &[u8]) -> Option<Zeroizing<Vec<u8>>>;

/// Decrypts one value with the key it names. `None` when it is not this format, no
/// key fits, or it does not decrypt to UTF-8. The caller counts those and never logs
/// the value.
pub(super) fn decrypt(keys: &[Key], value: &str) -> Option<Zeroizing<String>> {
    let der = base64::engine::general_purpose::STANDARD
        .decode(value.trim())
        .ok()?;
    let mut all = Reader::new(&der).sequence()?;
    let key_id = all.octets()?;
    let mut algorithm = all.sequence()?;
    let data = all.octets()?;
    let cipher = algorithm.oid()?;
    let iv = algorithm.octets()?;
    let (key_len, open): (usize, Open) = if cipher == DES_EDE3_CBC {
        (24, des_ede3_cbc)
    } else if cipher == AES_256_CBC {
        (32, aes_256_cbc)
    } else {
        return None;
    };
    // A 3DES key comes out of key4.db as 24 bytes, an AES-256 key as 32. One ID can
    // name a key of each kind in a profile that moved from 3DES to AES.
    let key = keys
        .iter()
        .find(|k| k.id == key_id && k.bytes.len() == key_len)?;
    let plain = open(&key.bytes, iv, data)?;
    let text = std::str::from_utf8(&plain).ok()?;
    Some(Zeroizing::new(text.to_owned()))
}
