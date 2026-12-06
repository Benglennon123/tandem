//! What tandem reads from a WorkOS access token: when it expires and its session.
//!
//! tandem does not check the signature. It only holds the token to send it on, and
//! the server that receives it checks it against the WorkOS keys.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;

use crate::{AccountError, Result};

/// The claims tandem uses.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Claims {
    /// The WorkOS user ID.
    pub sub: String,
    /// The session ID, used to sign out.
    pub sid: String,
    /// Expiry, in seconds since the Unix epoch.
    pub exp: u64,
    /// The organization the session is in, if any.
    #[serde(default)]
    pub org_id: Option<String>,
}

impl Claims {
    /// Reads the claims of a JWT, without checking its signature.
    ///
    /// # Errors
    ///
    /// [`AccountError::BadToken`] when it is not a JWT with these claims.
    pub fn read(token: &str) -> Result<Self> {
        let mut parts = token.split('.');
        let payload = match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(_), Some(payload), Some(_), None) => payload,
            _ => return Err(AccountError::BadToken("not three parts".into())),
        };
        let bytes = URL_SAFE_NO_PAD
            .decode(payload.trim_end_matches('='))
            .map_err(|e| AccountError::BadToken(e.to_string()))?;
        serde_json::from_slice(&bytes).map_err(|e| AccountError::BadToken(e.to_string()))
    }

    /// Whether the token is expired, or will be within `margin_secs`, at `now` seconds.
    #[must_use]
    pub fn expires_within(&self, now: u64, margin_secs: u64) -> bool {
        self.exp <= now.saturating_add(margin_secs)
    }
}

/// Builds an unsigned JWT with `claims`, for tests in this crate.
#[cfg(test)]
pub(crate) fn token(claims: &serde_json::Value) -> String {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256"}"#);
    let payload = URL_SAFE_NO_PAD.encode(claims.to_string());
    format!("{header}.{payload}.sig")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claims() {
        let t = token(&serde_json::json!({
            "sub": "user_1", "sid": "session_1", "exp": 1000, "org_id": "org_1", "iat": 1
        }));
        let claims = Claims::read(&t).expect("claims");
        assert_eq!(claims.sid, "session_1");
        assert_eq!(claims.org_id.as_deref(), Some("org_1"));
        assert!(claims.expires_within(950, 60));
        assert!(!claims.expires_within(900, 60));
    }

    #[test]
    fn org_is_optional() {
        let t = token(&serde_json::json!({"sub": "u", "sid": "s", "exp": 1}));
        assert_eq!(Claims::read(&t).expect("claims").org_id, None);
    }

    #[test]
    fn rejects_garbage() {
        for t in ["", "a.b", "a.b.c.d", "a.!!!.c", "a.e30.c"] {
            assert!(Claims::read(t).is_err(), "{t}");
        }
    }
}
