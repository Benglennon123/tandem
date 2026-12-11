//! The saved logins, for the passwords page: list, show one, delete, undo.
//!
//! A [`Book`] goes through a hidden page of its own, never through a tab. Dropping it closes the page, and with it the chance to undo a delete. No MCP
//! call reaches a book. See ADR 0076.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use tandem_engine::EngineError;
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use super::Listing;
use super::book_wire::{self, Call};
use super::carrier::Carrier;
use super::live::{self, OPEN_TIMEOUT};
use crate::embed::devtools;

/// How long the store may take to answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(15);

/// A reply's bytes, wiped on drop since one may hold a password. `None` is an error.
type Answer = Option<Zeroizing<Vec<u8>>>;

/// Calls waiting for a reply, by call ID.
static WAITING: LazyLock<Mutex<HashMap<i32, oneshot::Sender<Answer>>>> =
    LazyLock::new(Mutex::default);

fn waiting() -> std::sync::MutexGuard<'static, HashMap<i32, oneshot::Sender<Answer>>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes `message` if it answers a book's call.
pub(super) fn deliver(message: &[u8]) -> bool {
    let mut waiting = waiting();
    if waiting.is_empty() {
        return false;
    }
    let Some((id, failed)) = book_wire::answers(message) else {
        return false;
    };
    let Some(waiter) = waiting.remove(&id) else {
        return false;
    };
    let _ = waiter.send((!failed).then(|| Zeroizing::new(message.to_vec())));
    true
}

/// Why a book could not be listed.
#[derive(Debug, thiserror::Error)]
pub enum BookError {
    /// There is no key to open the store with. Its logins are still there.
    #[error("the password store's key cannot be read")]
    NoKey,
    /// Anything else.
    #[error(transparent)]
    Engine(#[from] EngineError),
}

/// The Default profile's saved logins. Safe to hold on any thread.
pub struct Book {
    carrier: Carrier,
}

impl std::fmt::Debug for Book {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Book").finish_non_exhaustive()
    }
}

impl Book {
    /// Opens the logins.
    ///
    /// # Errors
    ///
    /// When passwords are off, CEF is not running or this CEF lacks patch 0012.
    pub async fn open() -> Result<Self, EngineError> {
        let carrier = Carrier::open(OPEN_TIMEOUT).await?;
        live::check(&carrier).await?;
        Ok(Self { carrier })
    }

    /// Every login and never-saved site, without passwords.
    ///
    /// # Errors
    ///
    /// [`BookError::NoKey`] when the store cannot be opened.
    pub async fn list(&self) -> Result<Listing, BookError> {
        let reply = self.call(Call::List).await?;
        book_wire::listing(&reply)
            .ok_or_else(|| live::unsupported("the password store sent no list"))?
            .ok_or(BookError::NoKey)
    }

    /// The password of `login`. Ask the human for Touch ID first.
    ///
    /// # Errors
    ///
    /// When the store no longer holds the login.
    pub async fn reveal(&self, login: i32) -> Result<Zeroizing<String>, EngineError> {
        let reply = self.call(Call::Reveal(login)).await?;
        book_wire::password(&reply)
            .ok_or_else(|| live::unsupported("the password store sent no password"))
    }

    /// Deletes `login`. [`Self::restore`] puts it back while this book is open.
    ///
    /// # Errors
    ///
    /// When the store still holds it.
    pub async fn remove(&self, login: i32) -> Result<(), EngineError> {
        self.call(Call::Remove(login)).await.map(drop)
    }

    /// Puts a deleted `login` back, unless one was saved in its place since.
    ///
    /// # Errors
    ///
    /// When the store did not take it.
    pub async fn restore(&self, login: i32) -> Result<(), EngineError> {
        self.call(Call::Restore(login)).await.map(drop)
    }

    /// Lets the password manager offer to save on a never-saved site again.
    ///
    /// # Errors
    ///
    /// When the store still holds it.
    pub async fn unblock(&self, realm: String) -> Result<(), EngineError> {
        self.call(Call::Unblock(realm)).await.map(drop)
    }

    async fn call(&self, call: Call) -> Result<Zeroizing<Vec<u8>>, EngineError> {
        let id = devtools::next_call_id();
        let (tx, rx) = oneshot::channel();
        waiting().insert(id, tx);
        let message = call.message(id);
        if !self
            .carrier
            .with_host(move |host| live::send(host, &message))
        {
            waiting().remove(&id);
            return Err(EngineError::Closed);
        }
        let reply = tokio::time::timeout(CALL_TIMEOUT, rx).await;
        waiting().remove(&id);
        match reply {
            Ok(Ok(Some(reply))) => Ok(reply),
            Ok(Ok(None)) => Err(live::unsupported("the password store refused")),
            Ok(Err(_)) => Err(EngineError::Closed),
            Err(_) => Err(live::unsupported("the password store did not answer")),
        }
    }
}
