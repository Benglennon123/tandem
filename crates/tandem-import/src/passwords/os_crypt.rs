//! Chromium's password encryption on macOS, from `components/os_crypt`.
//!
//! The key is PBKDF2-HMAC-SHA1 over the browser's Safe Storage secret, salt
//! `saltysalt`, 1003 rounds, 16 bytes. A value is `v10` followed by AES-128-CBC with
//! PKCS#7 padding and an IV of sixteen spaces. Pure: no Keychain, no files.

use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use zeroize::Zeroizing;

/// Chromium's fixed salt.
const SALT: &[u8] = b"saltysalt";
/// Chromium's PBKDF2 rounds on macOS.
const ROUNDS: u32 = 1003;
/// The prefix of every value this scheme encrypted.
const PREFIX: &[u8] = b"v10";
/// Chromium's fixed IV: sixteen spaces.
const IV: [u8; 16] = [b' '; 16];

/// An AES-128 key derived from a Safe Storage secret. Wiped on drop.
pub(crate) struct Key(Zeroizing<[u8; 16]>);

impl Key {
    /// Derives the key from the secret stored in the browser's Safe Storage item.
    pub(crate) fn derive(secret: &[u8]) -> Self {
        let mut key = Zeroizing::new([0u8; 16]);
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(secret, SALT, ROUNDS, key.as_mut());
        Self(key)
    }
}

/// Decrypts one `password_value`. `None` when the value is not `v10`, does not
/// decrypt, or is not UTF-8. The caller counts those and never logs the value.
pub(crate) fn decrypt(key: &Key, value: &[u8]) -> Option<Zeroizing<String>> {
    let body = value.strip_prefix(PREFIX)?;
    let mut buf = Zeroizing::new(body.to_vec());
    let raw: &[u8; 16] = &key.0;
    let decryptor = cbc::Decryptor::<aes::Aes128>::new(raw.into(), &IV.into());
    let len = decryptor.decrypt_padded::<Pkcs7>(&mut buf).ok()?.len();
    buf.truncate(len);
    let text = std::str::from_utf8(&buf).ok()?;
    Some(Zeroizing::new(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made with OpenSSL, not this code: `openssl kdf ... PBKDF2` over `peanuts`, then
    /// `openssl enc -aes-128-cbc` of `hunter2` with an IV of spaces.
    const SECRET: &[u8] = b"peanuts";
    const KEY: [u8; 16] = [
        0xD9, 0xA0, 0x9D, 0x49, 0x9B, 0x4E, 0x1B, 0x74, 0x61, 0xF2, 0x8E, 0x67, 0x97, 0x2C, 0x6D,
        0xBD,
    ];
    const CIPHERTEXT: [u8; 16] = [
        0x72, 0x18, 0xb8, 0xec, 0x87, 0x74, 0xbc, 0xaa, 0xd0, 0xe8, 0x30, 0x5f, 0x7a, 0x6c, 0xf9,
        0x65,
    ];

    fn value(body: &[u8]) -> Vec<u8> {
        [PREFIX, body].concat()
    }

    #[test]
    fn derives_chromiums_key() {
        assert_eq!(*Key::derive(SECRET).0, KEY);
    }

    #[test]
    fn decrypts_a_v10_value() {
        let key = Key::derive(SECRET);
        let plain = decrypt(&key, &value(&CIPHERTEXT));
        assert_eq!(plain.as_deref().map(String::as_str), Some("hunter2"));
    }

    #[test]
    fn refuses_other_prefixes_and_wrong_keys() {
        let key = Key::derive(SECRET);
        assert!(decrypt(&key, &CIPHERTEXT).is_none());
        assert!(decrypt(&key, &[b"v11".as_slice(), &CIPHERTEXT].concat()).is_none());
        assert!(decrypt(&Key::derive(b"walnuts"), &value(&CIPHERTEXT)).is_none());
        assert!(decrypt(&key, b"v10").is_none());
    }
}
