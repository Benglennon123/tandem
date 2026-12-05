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
            if off_screen() {
                place_off_screen(window);
            } else {
                window.orderFrontRegardless();
            }
        }
        tracing::info!("launched in the background, focus left alone");
    } else {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// Set by the energy benchmark with `1`: a background launch puts its window far
/// off screen, never in front of the human's, as the benchmark does with Chrome.
#[cfg(all(feature = "cef", target_os = "macos"))]
const OFF_SCREEN_VAR: &str = "TANDEM_BENCH_OFF_SCREEN";

/// Where an off screen window goes, as Chrome's `--window-position=-32000,-32000`.
#[cfg(all(feature = "cef", target_os = "macos"))]
const OFF_SCREEN_AT: f64 = -32000.0;

/// Whether the benchmark asked for the window off screen.
#[cfg(all(feature = "cef", target_os = "macos"))]
fn off_screen() -> bool {
    is_on(std::env::var(OFF_SCREEN_VAR).ok().as_deref())
}

/// Moves the window off screen and orders it in without raising it above other
/// apps. Ordering in can pull a window back on screen, so it moves again after.
#[cfg(all(feature = "cef", target_os = "macos"))]
fn place_off_screen(window: &objc2_app_kit::NSWindow) {
    let away = objc2_foundation::NSPoint::new(OFF_SCREEN_AT, OFF_SCREEN_AT);
    window.setFrameOrigin(away);
    window.orderFront(None);
    window.setFrameOrigin(away);
    let at = window.frame().origin;
    tracing::info!(
        x = at.x,
        y = at.y,
        "window placed off screen for the benchmark"
    );
}

/// Set by the energy benchmark: this many seconds after launch, every window goes
/// to the Dock, as a person leaves a browser in the background. The benchmark
/// minimizes Chromium browsers at the same point over DevTools.
#[cfg(all(feature = "cef", target_os = "macos"))]
const MINIMIZE_VAR: &str = "TANDEM_BENCH_MINIMIZE_SECS";

/// Minimizes every window once [`MINIMIZE_VAR`]'s seconds have passed, when set.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn minimize_from_env() {
    let Some(secs) = std::env::var(MINIMIZE_VAR)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
    else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("tandem-bench-minimize".to_owned())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(secs));
            tandem_engine_cef::embed::post_to_ui(|| {
                let Some(mtm) = objc2::MainThreadMarker::new() else {
                    return;
                };
                let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
                for window in app.windows().iter() {
                    if window.isVisible() {
                        // Minimizing a window far off screen hides no page, so
                        // it first comes on screen behind every other app's
                        // windows, never in front of the human's.
                        window.setFrameOrigin(objc2_foundation::NSPoint::new(0.0, 0.0));
                        window.orderBack(None);
                        window.miniaturize(None);
                    }
                }
                tracing::info!("minimized for the benchmark");
            });
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "the benchmark window will not minimize");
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
