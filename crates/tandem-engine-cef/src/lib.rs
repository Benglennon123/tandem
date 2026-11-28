//! CEF backend: the visible Chromium tabs the human uses.
//!
//! Without the `cef` feature this crate is a stub. Every call returns
//! [`EngineError::Unsupported`], and nothing links Chromium. That keeps default workspace
//! builds CEF free.
//!
//! With the `cef` feature it embeds Chromium through cef-rs:
//! - [`runtime`] owns process startup, the CEF message loop and shutdown,
//! - [`CefEngine::open_page`] opens a top level window with one browser view,
//! - [`CefPage::navigate`] loads a URL and waits until loading stops,
//! - `embed` (macOS) puts a browser inside a view the app owns, for the native chrome,
//! - `popup` (macOS) gives script popups, such as OAuth sign-in, their own window,
//! - `media` watches whether a visible page plays sound,
//! - `embed::download` (macOS) saves downloads to `~/Downloads`, named by [`download`],
//! - `tools` (macOS) zooms, prints and opens DevTools, and `context_menu` shows the
//!   right click menu as a native `NSMenu`,
//! - `prompts` (macOS) turns JavaScript dialogs and permission requests into prompts the
//!   app draws over the tab, and `notify` carries web notifications out of the page.
//! - [`private::PrivateContext`] is the in-memory request context private windows share.
//! - [`profile::ProfileContext`] is the on-disk request context of one named profile.
//!
//! Not done yet: the accessibility tree, input, and pointing CEF's cookie manager at the
//! shared `tandem-session` store.

// cef-rs is a thin FFI binding. Its wrapper macros and the macOS `NSApplication`
// subclass that CEF requires both expand to `unsafe` code. Only the `cef` build needs it.
#![cfg_attr(feature = "cef", allow(unsafe_code))]

use async_trait::async_trait;
use tandem_core::{AxTree, EngineKind, SessionId};
use tandem_engine::{EngineBackend, EngineError, Page, PageOwner};
use url::Url;

mod browser_slot;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod context_menu;
pub mod download;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod embed;
pub(crate) mod favicon;
pub(crate) mod file_name;
pub(crate) mod hang_watch;
pub mod live;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod mac;
pub(crate) mod media;
pub(crate) mod menu_items;
#[cfg(feature = "cef")]
mod notify;
#[cfg(feature = "cef")]
mod page;
#[cfg(feature = "cef")]
mod page_window;
#[cfg(feature = "cef")]
pub mod passkeys;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod popup;
mod popup_rules;
#[cfg(feature = "cef")]
pub mod private;
#[cfg(feature = "cef")]
pub mod profile;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod prompts;
pub(crate) mod quit;
#[cfg(feature = "cef")]
mod renderer_ping;
pub(crate) mod requests;
#[cfg(feature = "cef")]
pub mod runtime;
pub(crate) mod scroll_timing;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod scroll_watch;
pub(crate) mod shutdown_watch;
#[cfg(feature = "cef")]
mod sigterm;
pub(crate) mod site;
#[cfg(feature = "cef")]
mod startup;
pub(crate) mod switches;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod tools;

/// Errors from starting or running the CEF runtime.
#[derive(Debug, thiserror::Error)]
pub enum CefError {
    /// The current executable path could not be read.
    #[error("cannot find the current executable: {0}")]
    CurrentExe(#[from] std::io::Error),
    /// The CEF framework is not where an app bundle would put it.
    #[error("CEF framework not found at {0}. Run the shell from its app bundle (`just shell`).")]
    FrameworkMissing(std::path::PathBuf),
    /// The CEF framework exists but could not be loaded.
    #[error("failed to load the CEF framework at {0}")]
    FrameworkLoad(std::path::PathBuf),
    /// The process command line could not be handed to CEF.
    #[error("failed to read the process command line")]
    CommandLine,
    /// `cef_initialize` returned failure.
    #[error("CEF failed to initialize")]
    Initialize,
}

fn unsupported(what: &str) -> EngineError {
    EngineError::Unsupported {
        engine: EngineKind::Cef,
        what: what.to_owned(),
    }
}

/// The CEF engine. Cheap to clone.
///
/// Without the `cef` feature, or before [`runtime`] has started CEF, `open_page` returns
/// [`EngineError::Unsupported`].
#[derive(Debug, Default, Clone)]
pub struct CefEngine;

impl CefEngine {
    /// Creates the engine handle.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Like [`EngineBackend::open_page`], but returns the concrete page.
    ///
    /// # Errors
    ///
    /// [`EngineError::Unsupported`] if CEF is not built or not running.
    #[cfg(not(feature = "cef"))]
    pub async fn open(&self, _session: SessionId) -> Result<CefPage, EngineError> {
        Err(unsupported("cef backend not built"))
    }

    /// Like [`EngineBackend::open_page`], but returns the concrete page.
    ///
    /// # Errors
    ///
    /// [`EngineError::Unsupported`] if CEF is not running, or [`EngineError::Closed`] if
    /// the window could not be created.
    #[cfg(feature = "cef")]
    pub async fn open(&self, session: SessionId) -> Result<CefPage, EngineError> {
        // The session is not wired into CEF's cookie manager yet. Every page uses the
        // global request context for now.
        let _ = session;
        let handle = page::open().await?;
        Ok(CefPage { handle, url: None })
    }
}

#[async_trait]
impl EngineBackend for CefEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Cef
    }

    async fn open_page(&self, session: SessionId) -> Result<Box<dyn Page>, EngineError> {
        Ok(Box::new(self.open(session).await?))
    }
}

/// One CEF browser in its own top level window.
///
/// Dropping the page closes its window.
#[derive(Debug)]
pub struct CefPage {
    #[cfg(feature = "cef")]
    handle: page::PageHandle,
    url: Option<Url>,
}

impl CefPage {
    /// Waits until the window is closed, by the human or by CEF shutting down.
    pub async fn closed(&self) {
        #[cfg(feature = "cef")]
        self.handle.closed().await;
    }
}

#[async_trait]
impl Page for CefPage {
    #[cfg(not(feature = "cef"))]
    async fn navigate(&mut self, _url: &Url) -> Result<(), EngineError> {
        Err(unsupported("cef backend not built"))
    }

    #[cfg(feature = "cef")]
    async fn navigate(&mut self, url: &Url) -> Result<(), EngineError> {
        let landed = self.handle.navigate(url).await?;
        // Redirects can move us. Fall back to the requested URL if CEF reports nothing
        // parseable, such as an internal error page.
        self.url = Some(Url::parse(&landed).unwrap_or_else(|_| url.clone()));
        Ok(())
    }

    fn url(&self) -> Option<&Url> {
        self.url.as_ref()
    }

    async fn accessibility_tree(&self) -> Result<AxTree, EngineError> {
        Err(unsupported("accessibility tree"))
    }

    async fn click(&mut self, _node_ref: u64) -> Result<(), EngineError> {
        Err(unsupported("click"))
    }

    async fn type_text(&mut self, _node_ref: u64, _text: &str) -> Result<(), EngineError> {
        Err(unsupported("type_text"))
    }

    fn set_owner(&mut self, owner: PageOwner) {
        #[cfg(feature = "cef")]
        self.handle.set_owner(owner);
        #[cfg(not(feature = "cef"))]
        let _ = owner;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Holds for the stub, and for the `cef` build before the runtime has started.
    #[tokio::test]
    async fn open_page_without_runtime_is_unsupported() {
        let err = CefEngine::new()
            .open_page(SessionId::default())
            .await
            .err()
            .map(|e| e.should_escalate());
        assert_eq!(err, Some(true));
    }
}
