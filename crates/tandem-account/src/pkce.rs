//! PKCE for one sign-in: a secret verifier, its S256 challenge, and a state value.
//!
//! The verifier never leaves tandem until the code exchange, so a stolen redirect is
//! useless. The state ties the redirect to the sign-in that started it.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};

use crate::{AccountError, Result};

/// The secrets of one sign-in.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce {
    /// The code verifier, 43 URL-safe characters.
    pub verifier: String,
    /// `BASE64URL(SHA256(verifier))`.
    pub challenge: String,
    /// A random value WorkOS hands back in the redirect.
    pub state: String,
}

impl std::fmt::Debug for Pkce {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pkce").finish_non_exhaustive()
    }
}

impl Pkce {
    /// Fresh secrets from the system's randomness.
    ///
    /// # Errors
    ///
    /// [`AccountError::Random`] when the system has none to give.
    pub fn new() -> Result<Self> {
        Ok(Self::from_bytes(random()?, random()?))
    }

    /// Secrets from given random bytes. For tests and [`Pkce::new`].
    #[must_use]
    pub fn from_bytes(verifier: [u8; 32], state: [u8; 32]) -> Self {
        let verifier = URL_SAFE_NO_PAD.encode(verifier);
        Self {
            challenge: challenge(&verifier),
            verifier,
            state: URL_SAFE_NO_PAD.encode(state),
        }
    }
}

/// The S256 challenge for `verifier`.
#[must_use]
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn random() -> Result<[u8; 32]> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| AccountError::Random(e.to_string()))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_rfc_7636_example() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn verifier_has_the_length_rfc_7636_wants() {
        let pkce = Pkce::from_bytes([7; 32], [9; 32]);
        assert_eq!(pkce.verifier.len(), 43);
        assert_eq!(pkce.challenge, challenge(&pkce.verifier));
        assert_ne!(pkce.state, pkce.verifier);
    }

    #[test]
    fn new_is_random() {
        let a = Pkce::new().expect("pkce");
        let b = Pkce::new().expect("pkce");
        assert_ne!(a.verifier, b.verifier);
        assert_ne!(a.state, b.state);
    }

    #[test]
    fn debug_hides_secrets() {
        let pkce = Pkce::from_bytes([1; 32], [2; 32]);
        assert!(!format!("{pkce:?}").contains(&pkce.verifier));
    }
}
