//! Where a page may use Chromium's own passkeys, through CEF patch 0030.
//!
//! Without the passkey bridge ([`crate::passkeys`]) Chromium runs WebAuthn itself: a
//! passkey on this Mac with Touch ID, one on a phone by QR code, or a security key. It
//! starts a request even in a hidden tab, so an agent's tab could raise its dialog or a
//! Touch ID prompt over the human's work.
//!
//! Patch 0030 keeps passkeys off in a tab until tandem turns them on. [`arrived`] does
//! that in the human's tabs and popups, and [`follow_owner`] turns them off while an
//! agent drives the tab, which also ends a request the tab has. In a tab that is on,
//! Chromium asks before each request that would show something, and waits for no one: the
//! answer is given inside the call, and none means no. The app's [`Gate`] decides, with
//! the rule the bridge uses. A refused page gets a `NotAllowedError` at once.
//!
//! Passkey autofill is not asked about, since it shows nothing until the human picks a
//! passkey. It only needs a tab that is on.

#[cfg(all(feature = "cef", target_os = "macos"))]
mod live;
mod wire;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub use live::install;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use live::{arrived, follow_owner, forget, popup_arrived};

/// A page that wants to start a passkey request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asking {
    /// The browser that shows it.
    pub browser: i32,
    /// Where its window is, when it is a sign-in popup in a window of its own. `None`
    /// for a page in the chrome, which knows that itself.
    pub popup: Option<PopupWindow>,
}

/// A popup's window as it asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupWindow {
    /// It is on screen: visible, not minimized and not fully covered.
    pub visible: bool,
    /// It is the key window.
    pub key: bool,
}

/// Decides whether a page may start its request now. Called on the UI thread, and must
/// answer without waiting for anything.
pub type Gate = Box<dyn Fn(&Asking) -> bool>;
