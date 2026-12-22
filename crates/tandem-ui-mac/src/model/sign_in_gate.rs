//! Whether a page may start a passkey or nearby sign-in.
//!
//! Either one shows a dialog, a Touch ID prompt or a macOS sheet over the human's
//! work. Chromium starts a sign-in even in a hidden tab, so it asks here first, through
//! CEF patch 0030. The passkey bridge and the Bluetooth ask go around Chromium and ask
//! too. The browser process answers from what it knows itself, never from what the page
//! says. [`decide`] allows a request only
//! from the page in front of the key window, in the active app, with the human
//! driving and the asking frame the same origin as the page.

use url::Url;

/// Where the asking page sits, as the browser process sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Asker {
    /// The page is loading ahead from the command bar, not yet opened.
    pub loading_ahead: bool,
    /// An agent drives the tab now.
    pub agent_drives: bool,
    /// The page is the one in front of its window: the active tab, or the focused
    /// pane of a split, the open Glance, or a quick window's page.
    pub front: bool,
    /// Its window is on screen: visible, not minimized and not fully covered.
    pub window_visible: bool,
    /// Its window is the key window.
    pub window_key: bool,
    /// tandem is the active app.
    pub app_active: bool,
    /// The asking frame is the main frame or has the main frame's origin.
    pub same_origin: bool,
}

/// Why a request was refused. The page gets a `NotAllowedError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A page loading ahead asked before the human opened it.
    LoadingAhead,
    /// An agent drives the tab.
    Agent,
    /// A frame of another origin asked.
    CrossOriginFrame,
    /// The page is not the one in front: a background tab, a hidden pane or panel.
    NotFront,
    /// The window is hidden, minimized or covered.
    WindowHidden,
    /// The window is not key, or tandem is not the active app.
    NotFocused,
}

impl Refusal {
    /// A short name for logs.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::LoadingAhead => "loading ahead",
            Self::Agent => "agent drives",
            Self::CrossOriginFrame => "cross-origin frame",
            Self::NotFront => "not the front page",
            Self::WindowHidden => "window hidden",
            Self::NotFocused => "window not focused",
        }
    }

    /// The `NotAllowedError` message the page gets.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Agent => "agents cannot use passkeys. Ask the human with tandem.requestHuman",
            Self::CrossOriginFrame => "passkeys in cross-origin frames are not supported yet",
            Self::LoadingAhead | Self::NotFront | Self::WindowHidden | Self::NotFocused => {
                "the document is not focused"
            }
        }
    }
}

/// Allows a sign-in only from the focused page the human sees and drives.
///
/// # Errors
///
/// The first [`Refusal`] that applies.
pub fn decide(asker: &Asker) -> Result<(), Refusal> {
    if asker.loading_ahead {
        return Err(Refusal::LoadingAhead);
    }
    if asker.agent_drives {
        return Err(Refusal::Agent);
    }
    if !asker.same_origin {
        return Err(Refusal::CrossOriginFrame);
    }
    if !asker.front {
        return Err(Refusal::NotFront);
    }
    if !asker.window_visible {
        return Err(Refusal::WindowHidden);
    }
    if !(asker.window_key && asker.app_active) {
        return Err(Refusal::NotFocused);
    }
    Ok(())
}

/// True when `frame_url` has the same origin as `top_url`, the main frame's URL.
/// False for an address that does not parse or has an opaque origin.
#[must_use]
pub fn same_origin(frame_url: &str, top_url: &str) -> bool {
    let (Ok(frame), Ok(top)) = (Url::parse(frame_url), Url::parse(top_url)) else {
        return false;
    };
    let (frame, top) = (frame.origin(), top.origin());
    frame.is_tuple() && frame == top
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The focused, visible tab the human drives, in the active app.
    fn focused() -> Asker {
        Asker {
            loading_ahead: false,
            agent_drives: false,
            front: true,
            window_visible: true,
            window_key: true,
            app_active: true,
            same_origin: true,
        }
    }

    #[test]
    fn the_focused_visible_tab_may_sign_in() {
        assert_eq!(decide(&focused()), Ok(()));
    }

    #[test]
    fn a_background_tab_is_refused() {
        let asker = Asker {
            front: false,
            ..focused()
        };
        assert_eq!(decide(&asker), Err(Refusal::NotFront));
    }

    #[test]
    fn a_hidden_page_loading_ahead_is_refused() {
        let asker = Asker {
            loading_ahead: true,
            front: false,
            ..focused()
        };
        assert_eq!(decide(&asker), Err(Refusal::LoadingAhead));
        // Even if the chrome ever counted it as in front.
        let asker = Asker {
            loading_ahead: true,
            ..focused()
        };
        assert_eq!(decide(&asker), Err(Refusal::LoadingAhead));
    }

    #[test]
    fn a_tab_an_agent_drives_is_refused() {
        let asker = Asker {
            agent_drives: true,
            ..focused()
        };
        assert_eq!(decide(&asker), Err(Refusal::Agent));
        assert!(Refusal::Agent.message().contains("tandem.requestHuman"));
    }

    #[test]
    fn an_unfocused_window_is_refused() {
        let not_key = Asker {
            window_key: false,
            ..focused()
        };
        assert_eq!(decide(&not_key), Err(Refusal::NotFocused));
        let other_app = Asker {
            app_active: false,
            ..focused()
        };
        assert_eq!(decide(&other_app), Err(Refusal::NotFocused));
    }

    #[test]
    fn a_hidden_window_is_refused() {
        let asker = Asker {
            window_visible: false,
            ..focused()
        };
        assert_eq!(decide(&asker), Err(Refusal::WindowHidden));
    }

    #[test]
    fn a_cross_origin_frame_is_refused() {
        let asker = Asker {
            same_origin: false,
            ..focused()
        };
        assert_eq!(decide(&asker), Err(Refusal::CrossOriginFrame));
    }

    #[test]
    fn origins_compare_scheme_host_and_port() {
        let top = "https://example.com/login";
        assert!(same_origin(top, top));
        assert!(same_origin("https://example.com/frame?x=1", top));
        assert!(!same_origin("https://evil.example/frame", top));
        assert!(!same_origin("https://sub.example.com/", top));
        assert!(!same_origin("http://example.com/", top));
        assert!(!same_origin("https://example.com:8443/", top));
        assert!(!same_origin("data:text/html,hi", "data:text/html,hi"));
        assert!(!same_origin("", top));
    }

    #[test]
    fn refusals_read_as_not_focused_to_the_page() {
        for refusal in [
            Refusal::LoadingAhead,
            Refusal::NotFront,
            Refusal::WindowHidden,
            Refusal::NotFocused,
        ] {
            assert_eq!(refusal.message(), "the document is not focused");
        }
    }
}
