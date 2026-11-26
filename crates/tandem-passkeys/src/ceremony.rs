//! Checked passkey requests.
//!
//! The page script sends WebAuthn options in their JSON form, with binary fields as
//! base64url, the same shape as `PublicKeyCredentialCreationOptionsJSON` and
//! `PublicKeyCredentialRequestOptionsJSON` in WebAuthn Level 3. [`Ceremony::prepare`]
//! parses them and checks them against the frame's URL, which the browser supplies.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use url::{Host, Url};

use crate::PasskeysError;

/// COSE algorithm ES256. iCloud Keychain passkeys use only this one.
pub const COSE_ES256: i64 = -7;

/// Largest `user.id` WebAuthn allows, in bytes.
const MAX_USER_ID: usize = 64;

/// Which `navigator.credentials` call the page made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `navigator.credentials.create`: make a new passkey.
    Create,
    /// `navigator.credentials.get`: sign in with an existing passkey.
    Get,
}

impl Kind {
    /// Parses the kind the page script sends: `create` or `get`.
    #[must_use]
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "create" => Some(Self::Create),
            "get" => Some(Self::Get),
            _ => None,
        }
    }
}

/// The page's user verification preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UserVerification {
    /// Verify the user, or fail.
    Required,
    /// Verify the user if the authenticator can. The WebAuthn default.
    #[default]
    Preferred,
    /// Skip verification if the authenticator can.
    Discouraged,
}

impl UserVerification {
    /// The WebAuthn string, which is also AuthenticationServices' constant value.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Preferred => "preferred",
            Self::Discouraged => "discouraged",
        }
    }

    fn parse(value: Option<&str>) -> Self {
        // Unknown values are ignored, as the spec says for enums in dictionaries.
        match value {
            Some("required") => Self::Required,
            Some("discouraged") => Self::Discouraged,
            _ => Self::Preferred,
        }
    }
}

/// What the browser vouches for. The system turns it into `clientDataJSON`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientData {
    /// The relying party's challenge.
    pub challenge: Vec<u8>,
    /// The calling frame's origin, such as `https://example.com`.
    pub origin: String,
    /// The top frame's origin, set only when it differs from [`Self::origin`].
    pub top_origin: Option<String>,
}

/// A checked `create` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    /// Browser supplied client data.
    pub client: ClientData,
    /// The relying party ID the passkey is bound to.
    pub rp_id: String,
    /// The account name, such as an email address.
    pub user_name: String,
    /// The relying party's opaque user handle. 1 to 64 bytes.
    pub user_id: Vec<u8>,
    /// Credential IDs that must not be registered again.
    pub exclude: Vec<Vec<u8>>,
    /// User verification preference.
    pub user_verification: UserVerification,
    /// The page asked for the `credProps` extension.
    pub cred_props: bool,
}

/// A checked `get` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assertion {
    /// Browser supplied client data.
    pub client: ClientData,
    /// The relying party ID to sign in to.
    pub rp_id: String,
    /// Credential IDs the relying party accepts. Empty means any passkey for `rp_id`.
    pub allow: Vec<Vec<u8>>,
    /// User verification preference.
    pub user_verification: UserVerification,
}

/// One checked request, ready for the system manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ceremony {
    /// Make a passkey.
    Create(Registration),
    /// Sign in with a passkey.
    Get(Assertion),
}

impl Ceremony {
    /// Parses and checks a request from a page.
    ///
    /// `frame_url` is the calling frame's committed URL and `top_url` the main frame's,
    /// both read by the browser process. `options` is the page's `publicKey` options in
    /// WebAuthn JSON form.
    ///
    /// # Errors
    ///
    /// [`PasskeysError::Security`] if the frame is not a secure context or may not use
    /// the RP ID, [`PasskeysError::NotAllowed`] for cross-origin frames,
    /// [`PasskeysError::NotSupported`] for options the system manager cannot meet, and
    /// [`PasskeysError::Type`] for malformed options.
    pub fn prepare(
        kind: Kind,
        options: &str,
        frame_url: &str,
        top_url: &str,
    ) -> Result<Self, PasskeysError> {
        let origin = secure_origin(frame_url)?;
        let top = secure_origin(top_url)?;
        if origin.ascii_serialization() != top.ascii_serialization() {
            return Err(PasskeysError::NotAllowed(
                "passkeys in cross-origin frames are not supported yet".into(),
            ));
        }
        let host = effective_domain(frame_url)?;
        match kind {
            Kind::Create => prepare_create(options, &origin, &host).map(Self::Create),
            Kind::Get => prepare_get(options, &origin, &host).map(Self::Get),
        }
    }

    /// The relying party ID the ceremony runs for.
    #[must_use]
    pub fn rp_id(&self) -> &str {
        match self {
            Self::Create(r) => &r.rp_id,
            Self::Get(a) => &a.rp_id,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateJson {
    rp: RpJson,
    user: UserJson,
    challenge: String,
    #[serde(default)]
    pub_key_cred_params: Vec<ParamJson>,
    #[serde(default)]
    exclude_credentials: Vec<DescriptorJson>,
    #[serde(default)]
    authenticator_selection: Option<SelectionJson>,
    #[serde(default)]
    extensions: Option<ExtensionsJson>,
}

#[derive(Deserialize)]
struct RpJson {
    #[serde(default)]
    id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserJson {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct ParamJson {
    #[serde(rename = "type")]
    kind: String,
    alg: i64,
}

#[derive(Deserialize)]
struct DescriptorJson {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SelectionJson {
    #[serde(default)]
    authenticator_attachment: Option<String>,
    #[serde(default)]
    user_verification: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExtensionsJson {
    #[serde(default)]
    cred_props: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetJson {
    challenge: String,
    #[serde(default)]
    rp_id: Option<String>,
    #[serde(default)]
    allow_credentials: Vec<DescriptorJson>,
    #[serde(default)]
    user_verification: Option<String>,
}

fn prepare_create(
    options: &str,
    origin: &url::Origin,
    host: &str,
) -> Result<Registration, PasskeysError> {
    let json: CreateJson = serde_json::from_str(options)
        .map_err(|e| PasskeysError::Type(format!("bad creation options: {e}")))?;
    let rp_id = checked_rp_id(json.rp.id.as_deref(), host)?;
    let user_id = decode("user.id", &json.user.id)?;
    if user_id.is_empty() || user_id.len() > MAX_USER_ID {
        return Err(PasskeysError::Type("user.id must be 1 to 64 bytes".into()));
    }
    // An empty list means the WebAuthn defaults, which include ES256.
    let es256 = json.pub_key_cred_params.is_empty()
        || json
            .pub_key_cred_params
            .iter()
            .any(|p| p.kind == "public-key" && p.alg == COSE_ES256);
    if !es256 {
        return Err(PasskeysError::NotSupported(
            "the system password manager only makes ES256 passkeys".into(),
        ));
    }
    let selection = json.authenticator_selection.as_ref();
    if selection.and_then(|s| s.authenticator_attachment.as_deref()) == Some("cross-platform") {
        return Err(PasskeysError::NotSupported(
            "security keys are not supported yet".into(),
        ));
    }
    Ok(Registration {
        client: client_data(&json.challenge, origin)?,
        rp_id,
        user_name: json.user.name,
        user_id,
        exclude: descriptors(&json.exclude_credentials)?,
        user_verification: UserVerification::parse(
            selection.and_then(|s| s.user_verification.as_deref()),
        ),
        cred_props: json.extensions.is_some_and(|e| e.cred_props),
    })
}

fn prepare_get(
    options: &str,
    origin: &url::Origin,
    host: &str,
) -> Result<Assertion, PasskeysError> {
    let json: GetJson = serde_json::from_str(options)
        .map_err(|e| PasskeysError::Type(format!("bad request options: {e}")))?;
    Ok(Assertion {
        client: client_data(&json.challenge, origin)?,
        rp_id: checked_rp_id(json.rp_id.as_deref(), host)?,
        allow: descriptors(&json.allow_credentials)?,
        user_verification: UserVerification::parse(json.user_verification.as_deref()),
    })
}

fn client_data(challenge: &str, origin: &url::Origin) -> Result<ClientData, PasskeysError> {
    let challenge = decode("challenge", challenge)?;
    if challenge.is_empty() {
        return Err(PasskeysError::Type("challenge is empty".into()));
    }
    Ok(ClientData {
        challenge,
        origin: origin.ascii_serialization(),
        // Same-origin only for now, so the top origin is never set.
        top_origin: None,
    })
}

fn descriptors(list: &[DescriptorJson]) -> Result<Vec<Vec<u8>>, PasskeysError> {
    list.iter()
        // Unknown credential types are skipped, as the spec says.
        .filter(|d| d.kind.as_deref().is_none_or(|k| k == "public-key"))
        .map(|d| decode("credential id", &d.id))
        .collect()
}

fn decode(field: &str, value: &str) -> Result<Vec<u8>, PasskeysError> {
    URL_SAFE_NO_PAD
        .decode(value.trim_end_matches('='))
        .map_err(|_| PasskeysError::Type(format!("{field} is not base64url")))
}

/// The frame's origin, if it is a secure context WebAuthn accepts.
fn secure_origin(url: &str) -> Result<url::Origin, PasskeysError> {
    let parsed =
        Url::parse(url).map_err(|_| PasskeysError::Security("the page has no origin".into()))?;
    let local = matches!(parsed.host(), Some(Host::Domain(d)) if is_localhost(d))
        || matches!(parsed.host(), Some(Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(parsed.host(), Some(Host::Ipv6(ip)) if ip.is_loopback());
    let secure = parsed.scheme() == "https" || (parsed.scheme() == "http" && local);
    if !secure {
        return Err(PasskeysError::Security(
            "passkeys need https, or http on localhost".into(),
        ));
    }
    Ok(parsed.origin())
}

fn is_localhost(domain: &str) -> bool {
    domain == "localhost" || domain.ends_with(".localhost")
}

/// The frame's effective domain: its host, lowercased.
fn effective_domain(url: &str) -> Result<String, PasskeysError> {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .ok_or_else(|| PasskeysError::Security("the page has no host".into()))
}

/// Checks the page's RP ID against the frame's host, defaulting to the host.
///
/// WebAuthn allows the host itself, or a parent domain that is not a public suffix.
fn checked_rp_id(rp_id: Option<&str>, host: &str) -> Result<String, PasskeysError> {
    let Some(rp_id) = rp_id else {
        return Ok(host.to_owned());
    };
    let rp_id = rp_id.to_ascii_lowercase();
    if rp_id == host {
        return Ok(rp_id);
    }
    let is_ip = host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[');
    let parent = host
        .strip_suffix(rp_id.as_str())
        .is_some_and(|rest| rest.ends_with('.'));
    let suffix = psl::suffix_str(&rp_id).is_none_or(|s| s == rp_id);
    if is_ip || !parent || suffix || rp_id.is_empty() {
        return Err(PasskeysError::Security(format!(
            "{host} may not use the RP ID {rp_id}"
        )));
    }
    Ok(rp_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    fn create_json(rp_id: Option<&str>) -> String {
        serde_json::json!({
            "rp": { "id": rp_id, "name": "Example" },
            "user": { "id": b64(b"user-1"), "name": "ada@example.com", "displayName": "Ada" },
            "challenge": b64(b"0123456789abcdef"),
            "pubKeyCredParams": [{ "type": "public-key", "alg": -7 }, { "type": "public-key", "alg": -257 }],
            "excludeCredentials": [{ "type": "public-key", "id": b64(b"old") }],
            "authenticatorSelection": { "residentKey": "required", "userVerification": "required" },
            "extensions": { "credProps": true }
        })
        .to_string()
    }

    #[test]
    fn create_parses_and_defaults_rp_id_to_host() {
        let ceremony = Ceremony::prepare(
            Kind::Create,
            &create_json(None),
            "https://login.example.com/signup",
            "https://login.example.com/",
        )
        .unwrap();
        let Ceremony::Create(reg) = ceremony else {
            panic!("expected create");
        };
        assert_eq!(reg.rp_id, "login.example.com");
        assert_eq!(reg.client.origin, "https://login.example.com");
        assert_eq!(reg.client.challenge, b"0123456789abcdef");
        assert_eq!(reg.user_id, b"user-1");
        assert_eq!(reg.exclude, vec![b"old".to_vec()]);
        assert_eq!(reg.user_verification, UserVerification::Required);
        assert!(reg.cred_props);
    }

    #[test]
    fn rp_id_may_be_a_registrable_parent() {
        let ok = Ceremony::prepare(
            Kind::Create,
            &create_json(Some("Example.com")),
            "https://login.example.com/",
            "https://login.example.com/",
        );
        assert_eq!(ok.unwrap().rp_id(), "example.com");
    }

    #[test]
    fn rp_id_must_match_the_origin() {
        for (rp, url) in [
            ("evil.com", "https://example.com/"),
            ("ample.com", "https://example.com/"),
            ("com", "https://example.com/"),
            ("co.uk", "https://shop.co.uk/"),
            ("1.2.3", "https://4.1.2.3/"),
        ] {
            let err = Ceremony::prepare(Kind::Create, &create_json(Some(rp)), url, url);
            assert!(
                matches!(err, Err(PasskeysError::Security(_))),
                "{rp} on {url}: {err:?}"
            );
        }
    }

    #[test]
    fn insecure_origins_are_refused() {
        for url in [
            "http://example.com/",
            "file:///tmp/a.html",
            "about:blank",
            "data:text/html,x",
        ] {
            let err = Ceremony::prepare(Kind::Get, r#"{"challenge":"AAAA"}"#, url, url);
            assert!(matches!(err, Err(PasskeysError::Security(_))), "{url}");
        }
    }

    #[test]
    fn localhost_over_http_is_allowed() {
        let ok = Ceremony::prepare(
            Kind::Get,
            r#"{"challenge":"AAAA"}"#,
            "http://localhost:8080/",
            "http://localhost:8080/",
        );
        assert_eq!(ok.unwrap().rp_id(), "localhost");
    }

    #[test]
    fn cross_origin_frames_are_refused() {
        let err = Ceremony::prepare(
            Kind::Get,
            r#"{"challenge":"AAAA"}"#,
            "https://idp.example.net/frame",
            "https://shop.example.com/",
        );
        assert!(matches!(err, Err(PasskeysError::NotAllowed(_))));
    }

    #[test]
    fn get_parses_allow_list_and_skips_unknown_types() {
        let json = serde_json::json!({
            "challenge": b64(b"challenge"),
            "rpId": "example.com",
            "allowCredentials": [
                { "type": "public-key", "id": b64(b"a") },
                { "type": "something-else", "id": "!!" }
            ],
            "userVerification": "discouraged"
        })
        .to_string();
        let Ok(Ceremony::Get(get)) = Ceremony::prepare(
            Kind::Get,
            &json,
            "https://example.com/",
            "https://example.com/",
        ) else {
            panic!("expected get");
        };
        assert_eq!(get.allow, vec![b"a".to_vec()]);
        assert_eq!(get.user_verification, UserVerification::Discouraged);
    }

    #[test]
    fn unsupported_options_are_refused() {
        let url = "https://example.com/";
        let mut rs256_only: serde_json::Value = serde_json::from_str(&create_json(None)).unwrap();
        rs256_only["pubKeyCredParams"] = serde_json::json!([{ "type": "public-key", "alg": -257 }]);
        let err = Ceremony::prepare(Kind::Create, &rs256_only.to_string(), url, url);
        assert!(matches!(err, Err(PasskeysError::NotSupported(_))));

        let mut key: serde_json::Value = serde_json::from_str(&create_json(None)).unwrap();
        key["authenticatorSelection"]["authenticatorAttachment"] = "cross-platform".into();
        let err = Ceremony::prepare(Kind::Create, &key.to_string(), url, url);
        assert!(matches!(err, Err(PasskeysError::NotSupported(_))));
    }

    #[test]
    fn malformed_options_are_type_errors() {
        let url = "https://example.com/";
        let mut long_user: serde_json::Value = serde_json::from_str(&create_json(None)).unwrap();
        long_user["user"]["id"] = b64(&[7; 65]).into();
        for options in [
            "not json".to_owned(),
            r#"{"challenge":"***"}"#.to_owned(),
            long_user.to_string(),
        ] {
            let kind = if options.contains("rp") {
                Kind::Create
            } else {
                Kind::Get
            };
            let err = Ceremony::prepare(kind, &options, url, url);
            assert!(matches!(err, Err(PasskeysError::Type(_))), "{options}");
        }
    }
}
