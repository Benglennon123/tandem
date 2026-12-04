//! Running tandem with nobody at it, as the launch tests do.
//!
//! `TANDEM_LAUNCH_BACKGROUND=1` launches without taking focus. The first window
//! still comes to the front, so the window server sees it and Chromium treats its
//! page as visible, but the app the human is typing in keeps the keyboard. Every
//! other step of the launch is the same.
//!
//! SIGTERM quits the way Cmd+Q does (see
//! `tandem_engine_cef::runtime::quit_on_sigterm`), so a stopped run saves its
//! session and exits cleanly instead of being recorded as a crash.

/// Whether this launch should leave focus where it is: `TANDEM_LAUNCH_BACKGROUND`.
pub(crate) fn background() -> bool {
    tandem_core::flags::LAUNCH_BACKGROUND.is_on()
}

/// Brings the first window to the front. A normal launch activates the app, which
/// takes focus. A background launch orders the window above other apps' windows
/// without activating, so it is on screen but the keyboard stays where it was.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn bring_to_front(
    app: &objc2_app_kit::NSApplication,
    window: Option<&objc2_app_kit::NSWindow>,
) {
    if background() {
        if let Some(window) = window {
            window.orderFrontRegardless();
        }
        tracing::info!("launched in the background, focus left alone");
    } else {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}
