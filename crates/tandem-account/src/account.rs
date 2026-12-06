//! The account: sign in, keep the session fresh, sign out.
//!
//! Only the refresh token is kept, in [`Secrets`]. The user and the access token live
//! in memory and come back from one refresh at launch. Blocking: run it off the main
//! thread.

use crate::authorize::{self, Screen};
use crate::claims::Claims;
use crate::config::Config;
use crate::pkce::Pkce;
use crate::secrets::Secrets;
use crate::workos::{Auth, Authenticated, User};
use crate::{AccountError, Result};

/// Refresh an access token this many seconds before it expires.
pub const REFRESH_MARGIN_SECS: u64 = 60;

/// A sign-in in progress: open [`SignIn::url`], then hand the redirect to
/// [`Account::finish_sign_in`].
#[derive(Debug, Clone)]
pub struct SignIn {
    /// The AuthKit page to open in the system sign-in sheet.
    pub url: url::Url,
    pkce: Pkce,
}

/// The signed-in session in memory.
#[derive(Debug, Clone)]
struct Session {
    user: User,
    access_token: String,
    claims: Claims,
    organization_id: Option<String>,
}

/// The tandem account on this profile.
#[derive(Debug)]
pub struct Account<A, S> {
    config: Config,
    auth: A,
    secrets: S,
    session: Option<Session>,
}

impl<A: Auth, S: Secrets> Account<A, S> {
    /// A signed-out account. Call [`Account::restore`] to pick up a kept session.
    pub fn new(config: Config, auth: A, secrets: S) -> Self {
        Self {
            config,
            auth,
            secrets,
            session: None,
        }
    }

    /// The person signed in, if anyone is.
    #[must_use]
    pub fn user(&self) -> Option<&User> {
        self.session.as_ref().map(|s| &s.user)
    }

    /// The organization the session is in, if any.
    #[must_use]
    pub fn organization_id(&self) -> Option<&str> {
        self.session.as_ref()?.organization_id.as_deref()
    }

    /// Picks up the session kept from last time, if there is one and it still holds.
    ///
    /// A session WorkOS ended is forgotten, and this returns `Ok(None)`.
    ///
    /// # Errors
    ///
    /// [`AccountError::Network`] or [`AccountError::Keychain`]. The kept token stays,
    /// so a later call can try again.
    pub fn restore(&mut self) -> Result<Option<&User>> {
        if self.secrets.load()?.is_none() {
            return Ok(None);
        }
        match self.refresh() {
            Ok(()) => Ok(self.user()),
            Err(AccountError::SignedOut) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Starts a sign-in on `screen`.
    ///
    /// # Errors
    ///
    /// [`AccountError::Random`] when the system has no randomness.
    pub fn start_sign_in(&self, screen: Screen) -> Result<SignIn> {
        let pkce = Pkce::new()?;
        let url = authorize::url(&self.config, &pkce, screen)?;
        Ok(SignIn { url, pkce })
    }

    /// Finishes `sign_in` with the redirect the sign-in sheet caught.
    ///
    /// # Errors
    ///
    /// See [`authorize::code_from_redirect`] and [`Auth::exchange`].
    pub fn finish_sign_in(&mut self, sign_in: &SignIn, redirect: &str) -> Result<&User> {
        let code = authorize::code_from_redirect(redirect, &sign_in.pkce.state)?;
        let authenticated = self.auth.exchange(&code, &sign_in.pkce.verifier)?;
        self.keep(authenticated)?;
        tracing::info!("account signed in");
        self.user().ok_or(AccountError::SignedOut)
    }

    /// An access token good for at least [`REFRESH_MARGIN_SECS`] more, refreshing if
    /// needed. `now` is seconds since the Unix epoch.
    ///
    /// # Errors
    ///
    /// [`AccountError::SignedOut`] when there is no session or WorkOS ended it.
    pub fn access_token(&mut self, now: u64) -> Result<String> {
        let fresh = self
            .session
            .as_ref()
            .filter(|s| !s.claims.expires_within(now, REFRESH_MARGIN_SECS))
            .map(|s| s.access_token.clone());
        if let Some(token) = fresh {
            return Ok(token);
        }
        self.refresh()?;
        self.session
            .as_ref()
            .map(|s| s.access_token.clone())
            .ok_or(AccountError::SignedOut)
    }

    /// Signs out: ends the session at WorkOS if it can, and forgets it here either way.
    ///
    /// # Errors
    ///
    /// [`AccountError::Keychain`] when the kept token cannot be removed.
    pub fn sign_out(&mut self) -> Result<()> {
        if let Some(session) = self.session.take()
            && let Err(e) = self.auth.end_session(&session.claims.sid)
        {
            tracing::warn!(error = %e, "could not end the account session at WorkOS");
        }
        self.secrets.clear()?;
        tracing::info!("account signed out");
        Ok(())
    }

    /// Swaps the kept refresh token for a new session. A refused token is forgotten.
    fn refresh(&mut self) -> Result<()> {
        let token = self.secrets.load()?.ok_or(AccountError::SignedOut)?;
        match self.auth.refresh(&token) {
            Ok(authenticated) => self.keep(authenticated),
            Err(AccountError::Refused { code, message }) => {
                tracing::info!(%code, %message, "account session ended");
                self.session = None;
                self.secrets.clear()?;
                Err(AccountError::SignedOut)
            }
            Err(e) => Err(e),
        }
    }

    fn keep(&mut self, authenticated: Authenticated) -> Result<()> {
        let claims = Claims::read(&authenticated.access_token)?;
        self.secrets.save(&authenticated.refresh_token)?;
        self.session = Some(Session {
            user: authenticated.user,
            access_token: authenticated.access_token,
            claims,
            organization_id: authenticated.organization_id,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::claims::token;
    use crate::secrets::InMemory;

    /// WorkOS in a box: hands out numbered tokens and records calls.
    #[derive(Default)]
    struct FakeAuth {
        calls: RefCell<Vec<String>>,
        refuse_refresh: bool,
        exp: u64,
    }

    impl FakeAuth {
        fn session(&self, n: usize) -> Authenticated {
            Authenticated {
                user: User {
                    id: "user_1".into(),
                    email: "a@b.c".into(),
                    first_name: None,
                    last_name: None,
                    profile_picture_url: None,
                },
                access_token: token(&serde_json::json!({
                    "sub": "user_1", "sid": "session_1", "exp": self.exp, "n": n
                })),
                refresh_token: format!("rt{n}"),
                organization_id: None,
            }
        }
    }

    impl Auth for FakeAuth {
        fn exchange(&self, code: &str, verifier: &str) -> Result<Authenticated> {
            assert_eq!(verifier.len(), 43);
            self.calls.borrow_mut().push(format!("exchange {code}"));
            Ok(self.session(1))
        }

        fn refresh(&self, refresh_token: &str) -> Result<Authenticated> {
            self.calls
                .borrow_mut()
                .push(format!("refresh {refresh_token}"));
            if self.refuse_refresh {
                return Err(AccountError::Refused {
                    code: "invalid_grant".into(),
                    message: "ended".into(),
                });
            }
            let n = self.calls.borrow().len();
            Ok(self.session(n))
        }

        fn end_session(&self, session_id: &str) -> Result<()> {
            self.calls.borrow_mut().push(format!("end {session_id}"));
            Err(AccountError::Network("offline".into()))
        }
    }

    fn account(auth: FakeAuth) -> Account<FakeAuth, InMemory> {
        let config = Config::from_client_id(Some("client_01")).expect("config");
        Account::new(config, auth, InMemory::default())
    }

    fn redirect(sign_in: &SignIn) -> String {
        format!(
            "tandem://auth/callback?code=c1&state={}",
            sign_in.pkce.state
        )
    }

    #[test]
    fn sign_in_keeps_only_the_refresh_token() {
        let mut account = account(FakeAuth {
            exp: 1000,
            ..FakeAuth::default()
        });
        let sign_in = account.start_sign_in(Screen::SignIn).expect("start");
        let user = account
            .finish_sign_in(&sign_in, &redirect(&sign_in))
            .expect("finish");
        assert_eq!(user.email, "a@b.c");
        assert_eq!(
            account.secrets.load().expect("load").as_deref(),
            Some("rt1")
        );
        assert_eq!(*account.auth.calls.borrow(), ["exchange c1"]);
    }

    #[test]
    fn a_forged_redirect_is_refused() {
        let mut account = account(FakeAuth::default());
        let sign_in = account.start_sign_in(Screen::SignIn).expect("start");
        let forged = "tandem://auth/callback?code=c1&state=other";
        assert!(matches!(
            account.finish_sign_in(&sign_in, forged),
            Err(AccountError::StateMismatch)
        ));
        assert!(account.auth.calls.borrow().is_empty());
        assert!(account.user().is_none());
    }

    #[test]
    fn access_token_refreshes_near_expiry_and_rotates() {
        let mut account = account(FakeAuth {
            exp: 1000,
            ..FakeAuth::default()
        });
        let sign_in = account.start_sign_in(Screen::SignIn).expect("start");
        account
            .finish_sign_in(&sign_in, &redirect(&sign_in))
            .expect("finish");
        let first = account.access_token(500).expect("fresh");
        assert_eq!(account.auth.calls.borrow().len(), 1);
        let second = account.access_token(950).expect("refreshed");
        assert_ne!(first, second);
        assert_eq!(
            account.auth.calls.borrow().last().map(String::as_str),
            Some("refresh rt1")
        );
        assert_eq!(
            account.secrets.load().expect("load").as_deref(),
            Some("rt2")
        );
    }

    #[test]
    fn restore_with_nothing_kept_makes_no_call() {
        let mut account = account(FakeAuth::default());
        assert!(account.restore().expect("restore").is_none());
        assert!(account.auth.calls.borrow().is_empty());
    }

    #[test]
    fn restore_picks_up_a_kept_session() {
        let mut account = account(FakeAuth {
            exp: 1000,
            ..FakeAuth::default()
        });
        account.secrets.save("rt0").expect("save");
        assert!(account.restore().expect("restore").is_some());
        assert_eq!(*account.auth.calls.borrow(), ["refresh rt0"]);
    }

    #[test]
    fn an_ended_session_is_forgotten() {
        let mut account = account(FakeAuth {
            refuse_refresh: true,
            ..FakeAuth::default()
        });
        account.secrets.save("rt0").expect("save");
        assert!(account.restore().expect("restore").is_none());
        assert_eq!(account.secrets.load().expect("load"), None);
        assert!(matches!(
            account.access_token(0),
            Err(AccountError::SignedOut)
        ));
    }

    #[test]
    fn sign_out_forgets_even_offline() {
        let mut account = account(FakeAuth {
            exp: 1000,
            ..FakeAuth::default()
        });
        let sign_in = account.start_sign_in(Screen::SignIn).expect("start");
        account
            .finish_sign_in(&sign_in, &redirect(&sign_in))
            .expect("finish");
        account.sign_out().expect("sign out");
        assert!(account.user().is_none());
        assert_eq!(account.secrets.load().expect("load"), None);
        assert_eq!(
            account.auth.calls.borrow().last().map(String::as_str),
            Some("end session_1")
        );
    }
}
