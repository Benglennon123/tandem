//! NSS's password-based encryption, which wraps the check value and the keys in
//! `key4.db`. Pure: no files.
//!
//! Profiles since Firefox 72 use PBES2: PBKDF2-HMAC-SHA256, then AES-256-CBC. Older
//! ones use NSS's own key derivation with SHA-1, then 3DES-CBC. Both start from a
//! hash over the profile's global salt and the primary password, which is empty
//! unless the human set one.

use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use hmac::{Hmac, KeyInit, Mac};
use sha1::{Digest, Sha1};
use zeroize::Zeroizing;

use super::der::Reader;

/// PKCS #5 PBES2, 1.2.840.113549.1.5.13.
const PBES2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d];
/// PKCS #5 PBKDF2, 1.2.840.113549.1.5.12.
const PBKDF2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0c];
/// HMAC with SHA-256, 1.2.840.113549.2.9.
const HMAC_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x02, 0x09];
/// AES-256-CBC, 2.16.840.1.101.3.4.1.42.
pub(super) const AES_256_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2a];
/// 3DES-CBC, 1.2.840.113549.3.7.
pub(super) const DES_EDE3_CBC: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x03, 0x07];
/// PKCS #12 pbeWithSha1AndTripleDES-CBC, 1.2.840.113549.1.12.5.1.3, with NSS's own
/// key derivation.
const SHA1_3DES: &[u8] = &[
    0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x05, 0x01, 0x03,
];

/// The most PBKDF2 rounds a value may ask for. NSS uses 1 with no primary password
/// and 10,000 with one. A damaged file must not hang the import: with the cap on
/// keys in `key4`, the worst profile costs a few seconds.
const MAX_ROUNDS: u32 = 1_000_000;

/// Why a value did not decrypt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failed {
    /// Not a scheme this module reads.
    Unknown,
    /// The scheme is known and the result is not padded right: the wrong password.
    WrongPassword,
}

/// Decrypts AES-256-CBC with PKCS #7 padding. `None` for a wrong key or length.
pub(super) fn aes_256_cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let cipher = cbc::Decryptor::<aes::Aes256>::new_from_slices(key, iv).ok()?;
    let mut buf = Zeroizing::new(data.to_vec());
    let len = cipher.decrypt_padded::<Pkcs7>(&mut buf).ok()?.len();
    buf.truncate(len);
    Some(buf)
}

/// Decrypts 3DES-CBC with PKCS #7 padding. `None` for a wrong key or length.
pub(super) fn des_ede3_cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let cipher = cbc::Decryptor::<des::TdesEde3>::new_from_slices(key, iv).ok()?;
    let mut buf = Zeroizing::new(data.to_vec());
    let len = cipher.decrypt_padded::<Pkcs7>(&mut buf).ok()?.len();
    buf.truncate(len);
    Some(buf)
}

/// Decrypts one value from `key4.db`: `SEQUENCE { algorithm, OCTET STRING }`.
pub(super) fn decrypt(
    value: &[u8],
    global_salt: &[u8],
    password: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Failed> {
    let mut outer = Reader::new(value).sequence().ok_or(Failed::Unknown)?;
    let mut algorithm = outer.sequence().ok_or(Failed::Unknown)?;
    let data = outer.octets().ok_or(Failed::Unknown)?;
    let scheme = algorithm.oid().ok_or(Failed::Unknown)?;
    let params = algorithm.sequence().ok_or(Failed::Unknown)?;
    let start = start(global_salt, password);
    let plain = if scheme == PBES2 {
        pbes2(params, &start, data)?
    } else if scheme == SHA1_3DES {
        sha1_3des(params, &start, data)?
    } else {
        return Err(Failed::Unknown);
    };
    plain.ok_or(Failed::WrongPassword)
}

/// Where both schemes start: a hash over the global salt and the password. The salt's
/// length names the hash. NSS made 20 byte salts and used SHA-1 for years. The NSS in
/// Firefox 161 makes a 48 byte salt and uses SHA-384 when a primary password is set.
fn start(global_salt: &[u8], password: &[u8]) -> Zeroizing<Vec<u8>> {
    fn hash<D: Digest>(salt: &[u8], password: &[u8]) -> Zeroizing<Vec<u8>> {
        let mut hash = D::new();
        hash.update(salt);
        hash.update(password);
        Zeroizing::new(hash.finalize().to_vec())
    }
    match global_salt.len() {
        48 => hash::<sha2::Sha384>(global_salt, password),
        32 => hash::<sha2::Sha256>(global_salt, password),
        _ => hash::<Sha1>(global_salt, password),
    }
}

/// PBES2 as NSS writes it. `Ok(None)` when the padding is wrong.
fn pbes2(
    mut params: Reader<'_>,
    start: &[u8],
    data: &[u8],
) -> Result<Option<Zeroizing<Vec<u8>>>, Failed> {
    let mut kdf = params.sequence().ok_or(Failed::Unknown)?;
    let mut cipher = params.sequence().ok_or(Failed::Unknown)?;
    if kdf.oid() != Some(PBKDF2) {
        return Err(Failed::Unknown);
    }
    let mut kdf = kdf.sequence().ok_or(Failed::Unknown)?;
    let salt = kdf.octets().ok_or(Failed::Unknown)?;
    let rounds = kdf.integer().ok_or(Failed::Unknown)?;
    let key_len = kdf.integer().ok_or(Failed::Unknown)?;
    let prf = kdf
        .sequence()
        .and_then(|mut prf| prf.oid().map(<[u8]>::to_vec));
    if prf.as_deref() != Some(HMAC_SHA256)
        || key_len != 32
        || rounds == 0
        || rounds > MAX_ROUNDS
        || cipher.oid() != Some(AES_256_CBC)
    {
        return Err(Failed::Unknown);
    }
    // NSS stores 14 bytes and uses the whole DER value, header included, as the IV.
    let iv_tail = cipher.octets().ok_or(Failed::Unknown)?;
    let iv = match iv_tail.len() {
        14 => [&[0x04, 0x0e][..], iv_tail].concat(),
        16 => iv_tail.to_vec(),
        _ => return Err(Failed::Unknown),
    };
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(start, salt, rounds, key.as_mut());
    Ok(aes_256_cbc(key.as_slice(), &iv, data))
}

/// NSS's older scheme: a key and IV from HMAC-SHA1 over the entry salt, then 3DES.
/// `Ok(None)` when the padding is wrong.
fn sha1_3des(
    mut params: Reader<'_>,
    start: &[u8],
    data: &[u8],
) -> Result<Option<Zeroizing<Vec<u8>>>, Failed> {
    let salt = params.octets().ok_or(Failed::Unknown)?;
    let mut padded = salt.to_vec();
    padded.resize(salt.len().max(20), 0);
    let mut hash = Sha1::new();
    hash.update(start);
    hash.update(salt);
    let mixed = Zeroizing::new(<[u8; 20]>::from(hash.finalize()));
    let mac = |parts: &[&[u8]]| -> Result<Zeroizing<[u8; 20]>, Failed> {
        let mut mac =
            Hmac::<Sha1>::new_from_slice(mixed.as_slice()).map_err(|_| Failed::Unknown)?;
        for part in parts {
            mac.update(part);
        }
        Ok(Zeroizing::new(mac.finalize().into_bytes().into()))
    };
    let first = mac(&[&padded, salt])?;
    let chained = mac(&[&padded])?;
    let second = mac(&[chained.as_slice(), salt])?;
    let mut stream = Zeroizing::new([0u8; 40]);
    stream[..20].copy_from_slice(first.as_slice());
    stream[20..].copy_from_slice(second.as_slice());
    Ok(des_ede3_cbc(&stream[..24], &stream[32..], data))
}
