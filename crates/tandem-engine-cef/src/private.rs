//! The in-memory request context behind private windows.
//!
//! Chromium keeps cookies, cache and storage per request context. Normal tabs use the
//! global context, which lives in the profile's cache directory. Private tabs share one
//! [`PrivateContext`] with an empty cache path, so Chromium keeps everything in memory
//! and writes nothing to disk. Dropping the last handle ends the private session.

use cef::{CefString, RequestContext, RequestContextSettings, request_context_create_context};

/// A Chromium request context that keeps nothing on disk. Cheap to clone.
#[derive(Clone)]
pub struct PrivateContext {
    context: RequestContext,
}

impl std::fmt::Debug for PrivateContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrivateContext").finish_non_exhaustive()
    }
}

impl PrivateContext {
    /// Creates a fresh in-memory context. Call on the CEF UI thread while CEF runs.
    /// Returns `None` if CEF refuses.
    #[must_use]
    pub fn new() -> Option<Self> {
        let settings = RequestContextSettings {
            // An empty cache path makes Chromium keep cookies, cache and storage in memory.
            cache_path: CefString::from(""),
            persist_session_cookies: 0,
            ..Default::default()
        };
        let context = request_context_create_context(Some(&settings), None)?;
        tracing::info!("private request context created");
        Some(Self { context })
    }

    /// The context, for creating a browser in it.
    pub(crate) fn raw(&self) -> RequestContext {
        self.context.clone()
    }
}
