//! HTTP basic auth for the `auth/basic/` fixtures.
//!
//! One account, `ops` with password `night-shift-42`. A request without it gets a 401
//! and a `WWW-Authenticate` challenge, so the browser, not a form, has to sign in.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// Paths that need basic auth.
pub const PREFIX: &str = "auth/basic";
/// The only user name.
pub const USER: &str = "ops";
/// Its password.
pub const PASSWORD: &str = "night-shift-42";
/// The realm the challenge names.
pub const REALM: &str = "Status console";

/// The user name in a valid `Authorization: Basic` header, if there is one.
pub fn user(headers: &HeaderMap) -> Option<&'static str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, encoded) = value.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = STANDARD.decode(encoded.trim()).ok()?;
    let (name, password) = std::str::from_utf8(&decoded).ok()?.split_once(':')?;
    (name.eq_ignore_ascii_case(USER) && password == PASSWORD).then_some(USER)
}

/// The 401 that asks the browser to sign in.
pub fn challenge() -> Response {
    let mut response = (
        StatusCode::UNAUTHORIZED,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        "<!doctype html><title>Sign in needed</title><p>This console needs a sign in.</p>",
    )
        .into_response();
    let value = format!("Basic realm=\"{REALM}\", charset=\"UTF-8\"");
    if let Ok(value) = HeaderValue::from_str(&value) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn only_the_right_password_signs_in() {
        let good = STANDARD.encode(format!("{USER}:{PASSWORD}"));
        assert_eq!(user(&with(&format!("Basic {good}"))), Some(USER));
        assert_eq!(user(&with(&format!("basic {good}"))), Some(USER));
        let bad = STANDARD.encode(format!("{USER}:wrong"));
        assert_eq!(user(&with(&format!("Basic {bad}"))), None);
        assert_eq!(user(&with(&format!("Bearer {good}"))), None);
        assert_eq!(user(&HeaderMap::new()), None);
    }

    #[test]
    fn the_challenge_names_the_realm() {
        let response = challenge();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let value = response.headers()[header::WWW_AUTHENTICATE]
            .to_str()
            .unwrap();
        assert!(value.starts_with("Basic realm=\"Status console\""));
    }
}
