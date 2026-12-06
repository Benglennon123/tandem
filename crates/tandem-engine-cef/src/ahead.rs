//! Pages loading ahead, before the human opened them. See ADR 0054.
//!
//! The chrome loads the command bar's top match in a hidden page. Until the
//! human opens it, nothing of it may reach them or act for them, as with
//! Chromium's own prerendering:
//!
//! - Its main request says so with `Sec-Purpose: prefetch;prerender`, so a
//!   server can refuse it or not count it as a visit.
//! - A dialog, popup, download, login prompt, permission request, passkey or
//!   another app it asks for is refused, and so is the page: [`refuse`] tells the chrome,
//!   which drops it. It stays held until then, so nothing gets through meanwhile.
//!
//! Handlers ask [`holds`] by browser ID, on whichever CEF thread they run.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// The header a page loading ahead sends with its main request, as Chromium's
/// prerendering does.
pub const PURPOSE_HEADER: (&str, &str) = ("Sec-Purpose", "prefetch;prerender");

/// The header the request that warms a site's connection sends, as Chromium's
/// prefetch does. It loads nothing, so it is not a prerender. See
/// [`crate::preconnect`].
pub const WARM_PURPOSE_HEADER: (&str, &str) = ("Sec-Purpose", "prefetch");

/// What a page loading ahead asked for, which refused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holdback {
    /// An alert, confirm, prompt or leave-page dialog.
    Dialog,
    /// A new window or tab.
    Popup,
    /// A download.
    Download,
    /// A login for HTTP authentication.
    Login,
    /// A site permission, such as the camera or notifications.
    Permission,
    /// Another app, through a link such as `mailto:`.
    OtherApp,
    /// A passkey or a sign-in with a phone or security key nearby, which shows a
    /// system sheet or prompt.
    Passkey,
}

impl Holdback {
    /// A short name for logs.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Dialog => "dialog",
            Self::Popup => "popup",
            Self::Download => "download",
            Self::Login => "login",
            Self::Permission => "permission",
            Self::OtherApp => "other app",
            Self::Passkey => "passkey",
        }
    }
}

/// Told, once, when a page loading ahead is refused. Called on any CEF thread.
pub type Refused = Arc<dyn Fn(Holdback) + Send + Sync>;

/// Pages loading ahead, by browser ID. `None` once refused: still held.
static HELD: LazyLock<Mutex<HashMap<i32, Option<Refused>>>> = LazyLock::new(Mutex::default);

fn held<R>(f: impl FnOnce(&mut HashMap<i32, Option<Refused>>) -> R) -> R {
    f(&mut HELD.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Holds browser `id` as loading ahead. `refused` hears the first holdback.
pub(crate) fn hold(id: i32, refused: Refused) {
    held(|h| h.insert(id, Some(refused)));
}

/// Browser `id` was opened, or closed. It is a page like any other again.
pub(crate) fn release(id: i32) {
    held(|h| h.remove(&id));
}

/// True while browser `id` is loading ahead.
#[must_use]
pub(crate) fn holds(id: i32) -> bool {
    held(|h| h.contains_key(&id))
}

/// Refuses `what` if browser `id` is loading ahead, telling the chrome the
/// first time. Returns true when the caller must refuse it.
pub(crate) fn refuse(id: i32, what: Holdback) -> bool {
    let Some(slot) = held(|h| h.get_mut(&id).map(Option::take)) else {
        return false;
    };
    #[cfg(feature = "cef")]
    tracing::info!(
        browser = id,
        what = what.name(),
        "page loaded ahead refused"
    );
    if let Some(refused) = slot {
        refused(what);
    }
    true
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn a_held_page_is_refused_once_and_stays_held_until_released() {
        let told = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&told);
        hold(
            9001,
            Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
            }),
        );
        assert!(holds(9001));
        assert!(refuse(9001, Holdback::Popup));
        assert!(refuse(9001, Holdback::Dialog));
        assert_eq!(told.load(Ordering::SeqCst), 1);
        assert!(holds(9001));
        release(9001);
        assert!(!holds(9001));
        assert!(!refuse(9001, Holdback::Popup));
    }

    #[test]
    fn requests_ahead_say_why_they_were_sent() {
        assert_eq!(PURPOSE_HEADER, ("Sec-Purpose", "prefetch;prerender"));
        assert_eq!(WARM_PURPOSE_HEADER, ("Sec-Purpose", "prefetch"));
    }

    #[test]
    fn other_pages_are_never_refused() {
        assert!(!holds(9002));
        assert!(!refuse(9002, Holdback::Download));
    }

    #[test]
    fn a_held_page_asking_for_a_passkey_is_refused() {
        let told = Arc::new(Mutex::new(None));
        let seen = Arc::clone(&told);
        hold(
            9003,
            Arc::new(move |what| {
                *seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(what);
            }),
        );
        assert!(refuse(9003, Holdback::Passkey));
        assert_eq!(
            *told.lock().unwrap_or_else(PoisonError::into_inner),
            Some(Holdback::Passkey)
        );
        release(9003);
    }
}
