//! The AuthKit sign-in URL, and reading the redirect that comes back.

use url::Url;

use crate::config::{Config, REDIRECT_URI};
use crate::pkce::Pkce;
use crate::{AccountError, Result};

/// Which AuthKit screen to open on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    /// The sign-in screen.
    #[default]
    SignIn,
    /// The sign-up screen.
    SignUp,
}

/// The URL that opens AuthKit for this sign-in.
///
/// # Errors
///
/// [`AccountError::BadCallback`] only if the API host in `config` is not a URL.
pub fn url(config: &Config, pkce: &Pkce, screen: Screen) -> Result<Url> {
    let mut url = Url::parse(&config.api("/user_management/authorize"))
        .map_err(|e| AccountError::BadCallback(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("client_id", &config.client_id)
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("response_type", "code")
        .append_pair("provider", "authkit")
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &pkce.state)
        .append_pair(
            "screen_hint",
            match screen {
                Screen::SignIn => "sign-in",
                Screen::SignUp => "sign-up",
            },
        );
    Ok(url)
}

/// The authorization code in a redirect to [`REDIRECT_URI`], once its state is checked.
///
/// # Errors
///
/// - [`AccountError::BadCallback`] for a URL that is not the redirect, or has no code.
/// - [`AccountError::Refused`] when AuthKit sent an error instead of a code.
/// - [`AccountError::StateMismatch`] when the state is not `expected_state`.
pub fn code_from_redirect(redirect: &str, expected_state: &str) -> Result<String> {
    let url = Url::parse(redirect).map_err(|e| AccountError::BadCallback(e.to_string()))?;
    let base = Url::parse(REDIRECT_URI).map_err(|e| AccountError::BadCallback(e.to_string()))?;
    if url.scheme() != base.scheme()
        || url.host_str() != base.host_str()
        || url.path().trim_end_matches('/') != base.path()
    {
        // Never the query: it holds the code.
        return Err(AccountError::BadCallback(format!(
            "wrong redirect {}://{}{}",
            url.scheme(),
            url.host_str().unwrap_or_default(),
            url.path()
        )));
    }
    let param = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    if let Some(code) = param("error") {
        return Err(AccountError::Refused {
            code,
            message: param("error_description").unwrap_or_default(),
        });
    }
    if param("state").as_deref() != Some(expected_state) {
        return Err(AccountError::StateMismatch);
    }
    param("code")
        .filter(|c| !c.is_empty())
        .ok_or_else(|| AccountError::BadCallback("no code".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::from_client_id(Some("client_01")).expect("config")
    }

    #[test]
    fn url_carries_pkce_and_state() {
        let pkce = Pkce::from_bytes([1; 32], [2; 32]);
        let url = url(&config(), &pkce, Screen::SignUp).expect("url");
        assert_eq!(url.host_str(), Some("api.workos.com"));
        assert_eq!(url.path(), "/user_management/authorize");
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("client_id"), Some("client_01"));
        assert_eq!(get("redirect_uri"), Some(REDIRECT_URI));
        assert_eq!(get("provider"), Some("authkit"));
        assert_eq!(get("code_challenge"), Some(pkce.challenge.as_str()));
        assert_eq!(get("code_challenge_method"), Some("S256"));
        assert_eq!(get("state"), Some(pkce.state.as_str()));
        assert_eq!(get("screen_hint"), Some("sign-up"));
        assert!(!url.as_str().contains(&pkce.verifier));
    }

    #[test]
    fn a_trailing_slash_is_fine() {
        let code = code_from_redirect("tandem://auth/callback/?code=abc&state=s1", "s1");
        assert_eq!(code.expect("code"), "abc");
    }

    #[test]
    fn reads_the_code() {
        let code = code_from_redirect("tandem://auth/callback?code=abc&state=s1", "s1");
        assert_eq!(code.expect("code"), "abc");
    }

    #[test]
    fn rejects_another_sign_ins_state() {
        assert!(matches!(
            code_from_redirect("tandem://auth/callback?code=abc&state=s2", "s1"),
            Err(AccountError::StateMismatch)
        ));
        assert!(matches!(
            code_from_redirect("tandem://auth/callback?code=abc", "s1"),
            Err(AccountError::StateMismatch)
        ));
    }

    #[test]
    fn reports_an_authkit_error() {
        let err = code_from_redirect(
            "tandem://auth/callback?error=access_denied&error_description=No&state=s1",
            "s1",
        );
        assert!(matches!(err, Err(AccountError::Refused { code, .. }) if code == "access_denied"));
    }

    #[test]
    fn rejects_other_urls() {
        for url in [
            "https://auth/callback?code=a&state=s1",
            "tandem://other/callback?code=a&state=s1",
            "tandem://auth/elsewhere?code=a&state=s1",
            "not a url",
        ] {
            assert!(
                matches!(
                    code_from_redirect(url, "s1"),
                    Err(AccountError::BadCallback(_))
                ),
                "{url}"
            );
        }
        assert!(matches!(
            code_from_redirect("tandem://auth/callback?code=&state=s1", "s1"),
            Err(AccountError::BadCallback(_))
        ));
    }
}
