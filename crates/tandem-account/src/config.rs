//! The WorkOS client this build signs in with.
//!
//! The client ID is public, like an OAuth app's ID. Builds use the staging client
//! unless `TANDEM_WORKOS_CLIENT_ID` names another when tandem is built, such as the
//! production client for a release.

use crate::{AccountError, Result};

/// Where WorkOS sends the human back after sign-in. Registered in the WorkOS dashboard.
pub const REDIRECT_URI: &str = "tandem://auth/callback";

/// The scheme of [`REDIRECT_URI`]. The engine hands pages going to it to the app.
pub const CALLBACK_SCHEME: &str = "tandem";

/// The WorkOS staging client, in the Silvercan team. Public, not a secret.
pub const STAGING_CLIENT_ID: &str = "client_01M96A5K9TTCYQA5WJWVCD6SJ0";

/// The WorkOS API host.
pub const API_HOST: &str = "https://api.workos.com";

/// How tandem reaches WorkOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The WorkOS client ID, `client_...`.
    pub client_id: String,
    /// The API host, without a trailing slash.
    pub api_host: String,
}

impl Config {
    /// The config this build was made with: the staging client unless the build named
    /// another.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotConfigured`] when the build named a blank client ID.
    pub fn built_in() -> Result<Self> {
        Self::from_client_id(Some(
            option_env!("TANDEM_WORKOS_CLIENT_ID").unwrap_or(STAGING_CLIENT_ID),
        ))
    }

    /// A config for `client_id`, if it looks like one.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotConfigured`] when it is missing or blank.
    pub fn from_client_id(client_id: Option<&str>) -> Result<Self> {
        let client_id = client_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .ok_or(AccountError::NotConfigured)?;
        Ok(Self {
            client_id: client_id.to_owned(),
            api_host: API_HOST.to_owned(),
        })
    }

    /// The URL of a WorkOS API path, such as `/user_management/authenticate`.
    #[must_use]
    pub fn api(&self, path: &str) -> String {
        format!("{}{path}", self.api_host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_client_id_is_not_configured() {
        assert!(matches!(
            Config::from_client_id(None),
            Err(AccountError::NotConfigured)
        ));
        assert!(matches!(
            Config::from_client_id(Some("  ")),
            Err(AccountError::NotConfigured)
        ));
    }

    #[test]
    fn client_id_is_trimmed() {
        let config = Config::from_client_id(Some(" client_01 ")).expect("config");
        assert_eq!(config.client_id, "client_01");
        assert_eq!(
            config.api("/user_management/authenticate"),
            "https://api.workos.com/user_management/authenticate"
        );
    }

    #[test]
    fn builds_have_a_client() {
        assert!(
            Config::built_in()
                .expect("config")
                .client_id
                .starts_with("client_")
        );
    }

    #[test]
    fn scheme_matches_redirect() {
        assert!(REDIRECT_URI.starts_with(&format!("{CALLBACK_SCHEME}://")));
    }
}
