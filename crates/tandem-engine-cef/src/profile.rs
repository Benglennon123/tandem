//! Request contexts for named profiles.
//!
//! Chromium keeps cookies, cache and storage per request context. The Default
//! profile uses the global context, in `Default` under the root cache path. Each
//! named profile gets a [`ProfileContext`] of its own, kept on disk in
//! `space-<session>` beside it, so its logins survive a relaunch and never mix
//! with another profile's. [`crate::profile_dirs`] owns those folders, and
//! [`crate::runtime::run_browser`] records the root. See ADR 0018.
//!
//! Chromium keeps no history in a named profile. tandem keeps its own, and clearing
//! that does not reach Chromium's.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use cef::*;
use tandem_core::SessionId;

use crate::profile_dirs::{profile_dir, remove_set_aside, set_aside};

/// Chromium's preference that stops it from saving the pages a profile visits.
const NO_HISTORY: &str = "history.saving_disabled";

/// CEF's root cache path, set once when the runtime starts.
static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Records the root cache path. Called by the runtime before CEF starts.
pub(crate) fn set_root(root: &Path) {
    let _ = ROOT.set(root.to_path_buf());
}

/// Deletes the cookies, cache and storage of the profiles in `dropped`, whose
/// spaces are gone. Call before any of their pages could load. Each folder is
/// renamed at once, so the profile is gone even if the app stops here. The files go
/// on a thread of their own, and one a past run left half deleted goes too.
pub fn delete_dropped(dropped: &[SessionId]) {
    let Some(root) = ROOT.get() else {
        return;
    };
    for session in dropped {
        match set_aside(root, *session) {
            Ok(had_data) => tracing::info!(%session, had_data, "profile deleted"),
            Err(error) => tracing::warn!(%error, %session, "could not delete a profile"),
        }
    }
    let root = root.clone();
    let spawned = std::thread::Builder::new()
        .name("tandem-profile-delete".to_owned())
        .spawn(move || {
            for error in remove_set_aside(&root) {
                tracing::warn!(%error, "a deleted profile's files are still on disk");
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "deleted profiles stay on disk until the next launch");
    }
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
        let context =
            request_context_create_context(Some(&settings), Some(&mut ProfileReady::new(session)))?;
        tracing::info!(%session, "profile request context created");
        Some(Self { context, session })
    }

    /// The context, for creating a browser in it.
    pub(crate) fn raw(&self) -> RequestContext {
        self.context.clone()
    }
}

wrap_request_context_handler! {
    // Sets up a named profile once Chromium has it, before its first page.
    struct ProfileReady {
        session: SessionId,
    }

    impl RequestContextHandler {
        fn on_request_context_initialized(&self, context: Option<&mut RequestContext>) {
            let Some(context) = context else { return };
            let Some(mut yes) = value_create() else {
                return;
            };
            yes.set_bool(1);
            // CEF refuses the call without somewhere to put its error.
            let mut error = CefString::from("");
            let name = CefString::from(NO_HISTORY);
            if context.set_preference(Some(&name), Some(&mut yes), Some(&mut error)) == 1 {
                tracing::info!(session = %self.session, "profile ready");
            } else {
                tracing::warn!(session = %self.session, %error, "chromium keeps history in this profile");
            }
        }
    }
}
