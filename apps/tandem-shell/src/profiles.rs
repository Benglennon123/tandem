//! Which Chromium request context a tab's page loads in.
//!
//! A private window's pages load in its in-memory context. Otherwise a page loads
//! in its space's profile: the global context for Default, or the named profile's
//! own on-disk context, opened the first time one of its pages loads and kept for
//! the rest of the run, so its cookies never mix with another profile's. See
//! `tandem_ui_mac::model::profile`.
//!
//! Everything here runs on the main thread, which is CEF's UI thread on macOS.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2_app_kit::NSView;
use tandem_core::SessionId;
use tandem_engine_cef::embed::{EmbeddedBrowser, PageEvents};
use tandem_engine_cef::private::PrivateContext;
use tandem_engine_cef::profile::ProfileContext;

thread_local! {
    /// Named profiles' contexts, opened on first use.
    static CONTEXTS: RefCell<HashMap<SessionId, ProfileContext>> = RefCell::default();
}

/// Where a page loads, given its window's private context and its space's profile.
#[derive(Debug, Clone, Copy)]
enum Target<'a> {
    /// The private window's in-memory context.
    Private(&'a PrivateContext),
    /// The global context of the Default profile.
    Default,
    /// A named profile's on-disk context.
    Named(SessionId),
}

/// Picks the context. Private windows ignore the space's profile.
fn target(private: Option<&PrivateContext>, profile: Option<SessionId>) -> Target<'_> {
    match (private, profile) {
        (Some(context), _) => Target::Private(context),
        (None, None) => Target::Default,
        (None, Some(session)) => Target::Named(session),
    }
}

/// The named profile's context, opening it the first time.
fn context_of(session: SessionId) -> Option<ProfileContext> {
    CONTEXTS.with(|contexts| {
        let mut contexts = contexts.borrow_mut();
        if let Some(context) = contexts.get(&session) {
            return Some(context.clone());
        }
        let context = ProfileContext::open(session)?;
        contexts.insert(session, context.clone());
        Some(context)
    })
}

/// Starts a tab's page in `parent`, in the private context when one is given,
/// else in `profile`'s. Returns `None` if CEF refuses, or if a named profile's
/// context cannot open: its page never falls back to another profile's logins.
pub(crate) fn create(
    parent: &NSView,
    url: &str,
    background: u32,
    events: PageEvents,
    private: Option<&PrivateContext>,
    profile: Option<SessionId>,
) -> Option<EmbeddedBrowser> {
    match target(private, profile) {
        Target::Private(context) => {
            EmbeddedBrowser::create_in(parent, url, background, events, Some(context))
        }
        Target::Default => {
            EmbeddedBrowser::create_in_profile(parent, url, background, events, None)
        }
        Target::Named(session) => {
            let Some(context) = context_of(session) else {
                tracing::error!(%session, "no profile context. this tab cannot load its page");
                return None;
            };
            EmbeddedBrowser::create_in_profile(parent, url, background, events, Some(&context))
        }
    }
}

/// Warms `origin`'s connection in `profile`'s context, as the command bar asks.
/// Never in a private window: nothing it looks up ahead may leave it.
pub(crate) fn warm(
    origin: &str,
    connect: bool,
    private: Option<&PrivateContext>,
    profile: Option<SessionId>,
) {
    match target(private, profile) {
        Target::Private(_) => {}
        Target::Default => tandem_engine_cef::preconnect::warm(origin, connect, None),
        Target::Named(session) => {
            if let Some(context) = context_of(session) {
                tandem_engine_cef::preconnect::warm(origin, connect, Some(&context));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_pick_their_profile_outside_private_windows() {
        let work = SessionId::new();
        assert!(matches!(target(None, None), Target::Default));
        assert!(matches!(target(None, Some(work)), Target::Named(s) if s == work));
    }
}
