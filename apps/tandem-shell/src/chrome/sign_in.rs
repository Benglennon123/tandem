//! The sign-in gate for passkeys and nearby sign-in, filled from the chrome.
//!
//! Both show a dialog or a macOS prompt over the human's work. A page may start one
//! only when it is the focused page in front of the key window and the human drives
//! it. The decision is [`sign_in_gate::decide`], plain data with tests.

use objc2::rc::Retained;
use objc2_app_kit::{NSRunningApplication, NSWindow};
use tandem_core::TabId;
use tandem_engine_cef::passkey_gate::PopupWindow;
use tandem_ui_mac::mac::BrowserChrome;
use tandem_ui_mac::model::sign_in_gate::{self, Asker, Refusal};

/// Decides whether `tab` may start a sign-in from a frame at `frame_url`, with
/// `top_url` the main frame's. Answers with the window to show a sheet over.
pub(crate) fn check(
    tab: TabId,
    frame_url: &str,
    top_url: &str,
) -> Result<Retained<NSWindow>, Refusal> {
    check_page(tab, sign_in_gate::same_origin(frame_url, top_url))
}

/// Decides whether `tab` may start one of Chromium's own passkey requests. Chromium
/// checks the asking frame itself, so a cross-origin frame its page allowed may ask.
pub(crate) fn check_chromium(tab: TabId) -> Result<(), Refusal> {
    check_page(tab, true).map(|_| ())
}

/// Decides the same for a sign-in popup, which is always the human's and has a window
/// of its own. No window holds it as a tab.
pub(crate) fn check_popup(popup: PopupWindow) -> Result<(), Refusal> {
    sign_in_gate::decide(&Asker {
        loading_ahead: false,
        agent_drives: false,
        front: true,
        window_visible: popup.visible,
        window_key: popup.key,
        app_active: NSRunningApplication::currentApplication().isActive(),
        same_origin: true,
    })
}

fn check_page(tab: TabId, same_origin: bool) -> Result<Retained<NSWindow>, Refusal> {
    let found = super::with_tab(tab, |chrome| {
        chrome
            .sign_in_spot(tab)
            .map(|spot| (spot, agent_drives(chrome, tab)))
    })
    .flatten();
    // A page no window holds is in front of nothing.
    let Some((spot, agent_drives)) = found else {
        return Err(Refusal::NotFront);
    };
    let asker = Asker {
        loading_ahead: spot.loading_ahead,
        agent_drives,
        front: spot.front,
        window_visible: spot.window_visible,
        window_key: spot.window_key,
        app_active: spot.app_active,
        same_origin,
    };
    sign_in_gate::decide(&asker).map(|()| spot.window)
}

/// True when an agent controls `tab` now. A Glance, a quick window's page or a page
/// loading ahead is never an agent's, so only the tab model can say yes.
fn agent_drives(chrome: &BrowserChrome, tab: TabId) -> bool {
    chrome
        .browser()
        .and_then(|b| b.tab(tab).cloned())
        .and_then(|t| t.agent)
        .is_some_and(|a| a.control == tandem_core::Control::Agent)
}
