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

/// The variable that launches without taking focus.
pub(crate) const BACKGROUND_VAR: &str = "TANDEM_LAUNCH_BACKGROUND";

/// Whether this launch should leave focus where it is.
pub(crate) fn background() -> bool {
    is_on(std::env::var(BACKGROUND_VAR).ok().as_deref())
}

/// Whether a flag's value turns it on. Only `1` does.
fn is_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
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

#[cfg(test)]
mod tests {
    use super::is_on;

    #[test]
    fn only_one_turns_it_on() {
        assert!(is_on(Some("1")));
        assert!(is_on(Some(" 1\n")));
        assert!(!is_on(Some("0")));
        assert!(!is_on(Some("true")));
        assert!(!is_on(Some("")));
        assert!(!is_on(None));
    }
}
