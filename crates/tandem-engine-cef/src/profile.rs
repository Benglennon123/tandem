//! Request contexts for named profiles.
//!
//! Chromium keeps cookies, cache and storage per request context. The Default
//! profile uses the global context, in the root cache directory. Each named
//! profile gets a [`ProfileContext`] of its own, kept on disk in a directory
//! named by its session under the root, so its logins survive a relaunch and
//! never mix with another profile's. Chromium requires that directory to sit
//! inside the root cache path, which [`crate::runtime::run_browser`] records.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use cef::{CefString, RequestContext, RequestContextSettings, request_context_create_context};
use tandem_core::SessionId;

/// Directory under the root cache path that holds every named profile.
const PROFILES_DIR: &str = "profiles";

/// CEF's root cache path, set once when the runtime starts.
static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Records the root cache path. Called by the runtime before CEF starts.
pub(crate) fn set_root(root: &Path) {
    let _ = ROOT.set(root.to_path_buf());
}

/// Where a named profile keeps its cookies, cache and storage.
#[must_use]
pub fn profile_dir(root: &Path, session: SessionId) -> PathBuf {
    root.join(PROFILES_DIR).join(session.to_string())
}

/// A Chromium request context for one named profile. Cheap to clone.
#[derive(Clone)]
pub struct ProfileContext {
    context: RequestContext,
    session: SessionId,
}

impl std::fmt::Debug for ProfileContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileContext")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl ProfileContext {
    /// Opens the on-disk context of a named profile. Call on the CEF UI thread
    /// while CEF runs. Returns `None` before the runtime started, or if CEF refuses.
    #[must_use]
    pub fn open(session: SessionId) -> Option<Self> {
        let dir = profile_dir(ROOT.get()?, session);
        if let Err(error) = std::fs::create_dir_all(&dir) {
            tracing::error!(%error, %session, "could not make the profile directory");
            return None;
        }
        let settings = RequestContextSettings {
            cache_path: CefString::from(dir.to_string_lossy().as_ref()),
            persist_session_cookies: 1,
            ..Default::default()
        };
        let context = request_context_create_context(Some(&settings), None)?;
        tracing::info!(%session, "profile request context created");
        Some(Self { context, session })
    }

    /// The profile's session.
    #[must_use]
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// The context, for creating a browser in it.
    pub(crate) fn raw(&self) -> RequestContext {
        self.context.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_has_its_own_directory_under_the_root() {
        let root = Path::new("/tmp/cef");
        let a = SessionId::new();
        let b = SessionId::new();
        assert!(profile_dir(root, a).starts_with(root));
        assert_ne!(profile_dir(root, a), profile_dir(root, b));
        assert_eq!(profile_dir(root, a), profile_dir(root, a));
    }
}
