//! What the page receives after a ceremony.
//!
//! The JSON matches `RegistrationResponseJSON` and `AuthenticationResponseJSON` from
//! WebAuthn Level 3, with binary fields as base64url. The page script turns it back
//! into a `PublicKeyCredential`. For a new passkey we also fill in what
//! `getAuthenticatorData()`, `getPublicKey()` and `getPublicKeyAlgorithm()` return,
//! read from the attestation object.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value as Json, json};

use crate::cbor::{self, Value};

/// How the authenticator was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attachment {
    /// This Mac: iCloud Keychain.
    Platform,
    /// Another device, such as a phone over hybrid transport.
    CrossPlatform,
}

impl Attachment {
    fn as_str(self) -> &'static str {
        match self {
            Self::Platform => "platform",
            Self::CrossPlatform => "cross-platform",
        }
    }

    fn transports(self) -> &'static [&'static str] {
        match self {
            Self::Platform => &["hybrid", "internal"],
            Self::CrossPlatform => &["hybrid"],
        }
    }
}

/// A new passkey, as the system returned it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationResult {
    /// The new credential's ID.
    pub credential_id: Vec<u8>,
    /// `clientDataJSON`, built by the system from our client data.
    pub client_data_json: Vec<u8>,
    /// The CBOR attestation object.
    pub attestation_object: Vec<u8>,
    /// Where the passkey lives.
    pub attachment: Attachment,
}

/// A sign-in with an existing passkey, as the system returned it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssertionResult {
    /// The credential that signed.
    pub credential_id: Vec<u8>,
    /// `clientDataJSON`, built by the system from our client data.
    pub client_data_json: Vec<u8>,
    /// The signed authenticator data.
    pub authenticator_data: Vec<u8>,
    /// The signature over authenticator data and the client data hash.
    pub signature: Vec<u8>,
    /// The relying party's user handle, if the passkey has one.
    pub user_handle: Option<Vec<u8>>,
    /// Where the passkey lives.
    pub attachment: Attachment,
}

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

impl RegistrationResult {
    /// The page's `RegistrationResponseJSON`. `cred_props` echoes the extension output
    /// when the page asked for it. System passkeys are always discoverable.
    #[must_use]
    pub fn to_json(&self, cred_props: bool) -> Json {
        let auth_data = authenticator_data(&self.attestation_object);
        let key = auth_data.as_deref().and_then(credential_public_key);
        let algorithm = key.as_ref().and_then(|k| k.get(&Value::Int(3))?.as_int());
        let spki = key.as_ref().and_then(spki);
        let extensions = if cred_props {
            json!({ "credProps": { "rk": true } })
        } else {
            json!({})
        };
        let id = b64(&self.credential_id);
        json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "authenticatorAttachment": self.attachment.as_str(),
            "response": {
                "clientDataJSON": b64(&self.client_data_json),
                "attestationObject": b64(&self.attestation_object),
                "authenticatorData": auth_data.as_deref().map(b64),
                "publicKey": spki.as_deref().map(b64),
                "publicKeyAlgorithm": algorithm,
                "transports": self.attachment.transports(),
            },
            "clientExtensionResults": extensions,
        })
    }
}

impl AssertionResult {
    /// The page's `AuthenticationResponseJSON`.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let id = b64(&self.credential_id);
        json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "authenticatorAttachment": self.attachment.as_str(),
            "response": {
                "clientDataJSON": b64(&self.client_data_json),
                "authenticatorData": b64(&self.authenticator_data),
                "signature": b64(&self.signature),
                "userHandle": self.user_handle.as_deref().map(b64),
            },
            "clientExtensionResults": {},
        })
    }
}

/// `authData` from an attestation object.
fn authenticator_data(attestation_object: &[u8]) -> Option<Vec<u8>> {
    let (object, _) = cbor::decode(attestation_object)?;
    Some(
        object
            .get(&Value::Text("authData".into()))?
            .as_bytes()?
            .to_vec(),
    )
}

/// Flag bit: attested credential data is present.
const FLAG_AT: u8 = 0x40;

/// The COSE public key inside authenticator data, if it carries one.
fn credential_public_key(auth_data: &[u8]) -> Option<Value> {
    // rpIdHash (32), flags (1), signCount (4), then AAGUID (16) and credential ID length (2).
    let flags = *auth_data.get(32)?;
    if flags & FLAG_AT == 0 {
        return None;
    }
    let len_bytes = auth_data.get(53..55)?;
    let id_len = usize::from(u16::from_be_bytes([len_bytes[0], len_bytes[1]]));
    let key_start = 55usize.checked_add(id_len)?;
    let (key, _) = cbor::decode(auth_data.get(key_start..)?)?;
    Some(key)
}

/// DER prefix of a P-256 `SubjectPublicKeyInfo`, up to the uncompressed point.
const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

/// DER prefix of an Ed25519 `SubjectPublicKeyInfo`.
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// A COSE key as DER `SubjectPublicKeyInfo`, for `getPublicKey()`. ES256 and Ed25519
/// only. Others return `None`, which the spec allows.
fn spki(key: &Value) -> Option<Vec<u8>> {
    let field = |label: i128| key.get(&Value::Int(label));
    let kty = field(1)?.as_int()?;
    let crv = field(-1)?.as_int()?;
    let x = field(-2)?.as_bytes()?;
    match (kty, crv) {
        // EC2 on P-256.
        (2, 1) => {
            let y = field(-3)?.as_bytes()?;
            if x.len() != 32 || y.len() != 32 {
                return None;
            }
            let mut der = P256_SPKI_PREFIX.to_vec();
            der.push(0x04);
            der.extend_from_slice(x);
            der.extend_from_slice(y);
            Some(der)
        }
        // OKP on Ed25519.
        (1, 6) if x.len() == 32 => {
            let mut der = ED25519_SPKI_PREFIX.to_vec();
            der.extend_from_slice(x);
            Some(der)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A CBOR byte string header for `len` bytes, where `len` < 256.
    fn bstr(len: usize) -> Vec<u8> {
        let len = u8::try_from(len).unwrap();
        if len < 24 {
            vec![0x40 | len]
        } else {
            vec![0x58, len]
        }
    }

    fn es256_cose(x: &[u8; 32], y: &[u8; 32]) -> Vec<u8> {
        // {1: 2, 3: -7, -1: 1, -2: x, -3: y}
        let mut cose = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21];
        cose.extend(bstr(32));
        cose.extend_from_slice(x);
        cose.push(0x22);
        cose.extend(bstr(32));
        cose.extend_from_slice(y);
        cose
    }

    fn auth_data(cred_id: &[u8], cose: &[u8]) -> Vec<u8> {
        let mut data = vec![0xaa; 32];
        data.push(0x45); // UP, UV, AT
        data.extend_from_slice(&[0, 0, 0, 0]);
        data.extend_from_slice(&[0; 16]);
        data.extend_from_slice(&u16::try_from(cred_id.len()).unwrap().to_be_bytes());
        data.extend_from_slice(cred_id);
        data.extend_from_slice(cose);
        data
    }

    fn attestation_object(auth_data: &[u8]) -> Vec<u8> {
        // {"fmt": "none", "attStmt": {}, "authData": auth_data}
        let mut obj = vec![0xa3, 0x63, b'f', b'm', b't', 0x64, b'n', b'o', b'n', b'e'];
        obj.extend_from_slice(&[0x67, b'a', b't', b't', b'S', b't', b'm', b't', 0xa0]);
        obj.extend_from_slice(&[0x68, b'a', b'u', b't', b'h', b'D', b'a', b't', b'a']);
        obj.extend(bstr(auth_data.len()));
        obj.extend_from_slice(auth_data);
        obj
    }

    #[test]
    fn registration_json_carries_key_and_auth_data() {
        let (x, y) = ([1u8; 32], [2u8; 32]);
        let data = auth_data(b"cred", &es256_cose(&x, &y));
        let result = RegistrationResult {
            credential_id: b"cred".to_vec(),
            client_data_json: br#"{"type":"webauthn.create"}"#.to_vec(),
            attestation_object: attestation_object(&data),
            attachment: Attachment::Platform,
        };
        let json = result.to_json(true);
        assert_eq!(json["id"], b64(b"cred"));
        assert_eq!(json["rawId"], json["id"]);
        assert_eq!(json["authenticatorAttachment"], "platform");
        assert_eq!(json["response"]["authenticatorData"], b64(&data));
        assert_eq!(json["response"]["publicKeyAlgorithm"], -7);
        assert_eq!(
            json["response"]["transports"],
            json!(["hybrid", "internal"])
        );
        assert_eq!(json["clientExtensionResults"]["credProps"]["rk"], true);

        let spki = URL_SAFE_NO_PAD
            .decode(json["response"]["publicKey"].as_str().unwrap())
            .unwrap();
        assert_eq!(spki.len(), 91);
        assert_eq!(&spki[..26], &P256_SPKI_PREFIX);
        assert_eq!(spki[26], 0x04);
        assert_eq!(&spki[27..59], &x);
        assert_eq!(&spki[59..], &y);
    }

    #[test]
    fn registration_json_survives_odd_attestation() {
        let result = RegistrationResult {
            credential_id: vec![9],
            client_data_json: vec![],
            attestation_object: vec![0xff],
            attachment: Attachment::CrossPlatform,
        };
        let json = result.to_json(false);
        assert!(json["response"]["publicKey"].is_null());
        assert!(json["response"]["authenticatorData"].is_null());
        assert_eq!(json["response"]["transports"], json!(["hybrid"]));
        assert_eq!(json["clientExtensionResults"], json!({}));
    }

    #[test]
    fn assertion_json_matches_the_spec_shape() {
        let result = AssertionResult {
            credential_id: b"id".to_vec(),
            client_data_json: b"{}".to_vec(),
            authenticator_data: vec![1; 37],
            signature: vec![3; 70],
            user_handle: None,
            attachment: Attachment::Platform,
        };
        let json = result.to_json();
        assert_eq!(json["type"], "public-key");
        assert_eq!(json["response"]["signature"], b64(&[3; 70]));
        assert!(json["response"]["userHandle"].is_null());
    }
}
