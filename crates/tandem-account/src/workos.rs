//! The WorkOS calls: exchange a code, refresh a session, end a session.
//!
//! [`Auth`] is the boundary, so [`crate::Account`] is tested without a network.
//! [`WorkOs`] is the real one, over blocking HTTP. Call it off the main thread.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::Config;
use crate::{AccountError, Result};

/// The person signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// The WorkOS user ID.
    pub id: String,
    /// Their email address.
    pub email: String,
    /// Their first name, if given.
    #[serde(default)]
    pub first_name: Option<String>,
    /// Their last name, if given.
    #[serde(default)]
    pub last_name: Option<String>,
    /// Their picture, if any.
    #[serde(default)]
    pub profile_picture_url: Option<String>,
}

/// What WorkOS returns for a sign-in or a refresh.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Authenticated {
    /// The person signed in.
    pub user: User,
    /// A short-lived JWT for tandem's own services.
    pub access_token: String,
    /// The token that gets the next access token. It may change on every refresh.
    pub refresh_token: String,
    /// The organization the session is in, if any.
    #[serde(default)]
    pub organization_id: Option<String>,
}

impl std::fmt::Debug for Authenticated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Authenticated")
            .field("user", &self.user.id)
            .field("organization_id", &self.organization_id)
            .finish_non_exhaustive()
    }
}

/// The WorkOS calls tandem makes.
pub trait Auth {
    /// Swaps an authorization code and its PKCE verifier for a session.
    ///
    /// # Errors
    ///
    /// [`AccountError::Refused`] or [`AccountError::Network`].
    fn exchange(&self, code: &str, verifier: &str) -> Result<Authenticated>;

    /// Swaps a refresh token for a new session.
    ///
    /// # Errors
    ///
    /// [`AccountError::Refused`] when the session ended, or [`AccountError::Network`].
    fn refresh(&self, refresh_token: &str) -> Result<Authenticated>;

    /// Ends a session at WorkOS. Best effort.
    ///
    /// # Errors
    ///
    /// [`AccountError::Network`].
    fn end_session(&self, session_id: &str) -> Result<()>;
}

/// WorkOS over HTTPS.
#[derive(Debug, Clone)]
pub struct WorkOs {
    config: Config,
    http: reqwest::blocking::Client,
}

impl WorkOs {
    /// A client for `config`.
    ///
    /// # Errors
    ///
    /// [`AccountError::Network`] if the HTTP client cannot be built.
    pub fn new(config: Config) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("tandem")
            .build()
            .map_err(|e| AccountError::Network(e.to_string()))?;
        Ok(Self { config, http })
    }

    fn authenticate(&self, body: &serde_json::Value) -> Result<Authenticated> {
        let response = self
            .http
            .post(self.config.api("/user_management/authenticate"))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .map_err(|e| AccountError::Network(e.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .map_err(|e| AccountError::Network(e.to_string()))?;
        parse_authenticate(status.as_u16(), &text)
    }
}

impl Auth for WorkOs {
    fn exchange(&self, code: &str, verifier: &str) -> Result<Authenticated> {
        self.authenticate(&json!({
            "grant_type": "authorization_code",
            "client_id": self.config.client_id,
            "code": code,
            "code_verifier": verifier,
        }))
    }

    fn refresh(&self, refresh_token: &str) -> Result<Authenticated> {
        self.authenticate(&json!({
            "grant_type": "refresh_token",
            "client_id": self.config.client_id,
            "refresh_token": refresh_token,
        }))
    }

    fn end_session(&self, session_id: &str) -> Result<()> {
        let mut url = url::Url::parse(&self.config.api("/user_management/sessions/logout"))
            .map_err(|e| AccountError::Network(e.to_string()))?;
        url.query_pairs_mut().append_pair("session_id", session_id);
        let response = self
            .http
            .get(url)
            .send()
            .map_err(|e| AccountError::Network(e.to_string()))?;
        let status = response.status();
        // Never the whole URL: WorkOS may put tokens in it.
        let to = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|l| l.to_str().ok())
            .and_then(|l| url::Url::parse(l).ok())
            .and_then(|l| l.host_str().map(str::to_owned));
        tracing::info!(status = status.as_u16(), to = ?to, "account session logout");
        if status.is_success() || status.is_redirection() {
            Ok(())
        } else {
            Err(AccountError::Refused {
                code: format!("http_{}", status.as_u16()),
                message: "logout".into(),
            })
        }
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(default, alias = "code")]
    error: Option<String>,
    #[serde(default, alias = "message")]
    error_description: Option<String>,
}

/// Reads an `/user_management/authenticate` reply.
fn parse_authenticate(status: u16, body: &str) -> Result<Authenticated> {
    if (200..300).contains(&status) {
        return serde_json::from_str(body)
            .map_err(|e| AccountError::Network(format!("unreadable reply: {e}")));
    }
    let error: Option<ErrorBody> = serde_json::from_str(body).ok();
    let (code, message) = error
        .map(|e| (e.error, e.error_description))
        .unwrap_or_default();
    Err(AccountError::Refused {
        code: code.unwrap_or_else(|| format!("http_{status}")),
        message: message.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_session() {
        let body = r#"{
            "user": {"object": "user", "id": "user_1", "email": "a@b.c",
                     "first_name": "A", "last_name": null, "email_verified": true},
            "organization_id": null,
            "access_token": "at", "refresh_token": "rt",
            "authentication_method": "Password"
        }"#;
        let auth = parse_authenticate(200, body).expect("session");
        assert_eq!(auth.user.email, "a@b.c");
        assert_eq!(auth.user.first_name.as_deref(), Some("A"));
        assert_eq!(auth.refresh_token, "rt");
        assert_eq!(auth.organization_id, None);
        assert!(!format!("{auth:?}").contains("rt"));
    }

    #[test]
    fn reads_an_oauth_error() {
        let err = parse_authenticate(
            400,
            r#"{"error":"invalid_grant","error_description":"Session has already ended."}"#,
        );
        assert!(
            matches!(err, Err(AccountError::Refused { code, message }) if code == "invalid_grant" && message.contains("ended"))
        );
    }

    #[test]
    fn reads_an_api_error() {
        let err = parse_authenticate(422, r#"{"code":"invalid_request","message":"Bad"}"#);
        assert!(
            matches!(err, Err(AccountError::Refused { code, .. }) if code == "invalid_request")
        );
    }

    #[test]
    fn unreadable_error_keeps_the_status() {
        let err = parse_authenticate(502, "<html>");
        assert!(matches!(err, Err(AccountError::Refused { code, .. }) if code == "http_502"));
    }
}
