//! The saved logins the passwords page in Settings shows: Chromium's store, through the
//! engine's [`Book`]. Nothing here is reachable from MCP. See ADR
//! 0075.

use std::sync::Arc;

use tandem_engine::EngineError;
use tandem_engine_cef::passwords::{Book, BookError};
use tandem_ui_mac::mac::LoginBook;
use tandem_ui_mac::model::passwords::{Listed, Login, NeverSite};
use zeroize::Zeroizing;

use crate::passwords::wait;

struct Logins(Book);

/// Opens the logins. Blocks, so it runs on the page's own thread, never the main one.
pub(crate) fn open() -> Option<Arc<dyn LoginBook>> {
    match wait(Book::open())? {
        Ok(book) => Some(Arc::new(Logins(book))),
        Err(error) => {
            tracing::warn!(%error, "could not open the saved logins");
            None
        }
    }
}

/// Whether `what` worked. Logs why not.
fn done(what: &'static str, result: Option<Result<(), EngineError>>) -> bool {
    if let Some(Err(error)) = &result {
        tracing::warn!(%error, what, "a saved login did not change");
    }
    matches!(result, Some(Ok(())))
}

impl LoginBook for Logins {
    fn list(&self) -> Listed {
        match wait(self.0.list()) {
            Some(Ok(list)) => Listed::Ready(
                list.logins
                    .into_iter()
                    .map(|l| Login {
                        id: l.id,
                        origin: l.origin,
                        username: l.username,
                    })
                    .collect(),
                list.never
                    .into_iter()
                    .map(|n| NeverSite {
                        realm: n.realm,
                        origin: n.origin,
                    })
                    .collect(),
            ),
            Some(Err(BookError::NoKey)) => {
                tracing::warn!("the password store's key cannot be read");
                Listed::NoKey
            }
            Some(Err(error)) => {
                tracing::warn!(%error, "could not list the saved logins");
                Listed::Failed
            }
            None => Listed::Failed,
        }
    }

    fn reveal(&self, id: i32) -> Option<Zeroizing<String>> {
        wait(self.0.reveal(id))?
            .inspect_err(|error| tracing::warn!(%error, "could not read a password"))
            .ok()
    }

    fn remove(&self, id: i32) -> bool {
        done("remove", wait(self.0.remove(id)))
    }

    fn restore(&self, id: i32) -> bool {
        done("restore", wait(self.0.restore(id)))
    }

    fn unblock(&self, realm: &str) -> bool {
        done("unblock", wait(self.0.unblock(realm.to_owned())))
    }
}
