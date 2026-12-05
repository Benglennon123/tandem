//! Running tandem with nobody at it, as the launch tests do.
//!
//! `TANDEM_LAUNCH_BACKGROUND=1` launches without taking focus. The first window
//! still comes to the front, so the window server sees it and Chromium treats its
//! page as visible, but the app the human is typing in keeps the keyboard. Every
//! other step of the launch is the same.
//!
//! `TANDEM_BENCH_BEHIND=1`, which the day benchmark sets, makes every window fully
//! transparent (`model::windows::BENCH_BEHIND_ENV`) and orders the first one behind
//! every other app's, so a run that lasts minutes never shows over the human's
//! work. tandem tells Chromium which tab is in front itself, so pages still count
//! as visible.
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
        let behind = tandem_ui_mac::model::windows::bench_behind(
            std::env::var(tandem_ui_mac::model::windows::BENCH_BEHIND_ENV)
                .ok()
                .as_deref(),
        );
        if let Some(window) = window {
            if off_screen() {
                place_off_screen(window);
            } else if behind {
                window.orderBack(None);
            } else {
                window.orderFrontRegardless();
            }
        }
        tracing::info!(behind, "launched in the background, focus left alone");
    } else {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// Where an off screen window goes, as Chrome's `--window-position=-32000,-32000`.
#[cfg(all(feature = "cef", target_os = "macos"))]
const OFF_SCREEN_AT: f64 = -32000.0;

/// Whether the benchmark asked for the window off screen, with
/// `TANDEM_BENCH_OFF_SCREEN=1`.
#[cfg(all(feature = "cef", target_os = "macos"))]
fn off_screen() -> bool {
    tandem_core::flags::BENCH_OFF_SCREEN.is_on()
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

/// Minimizes every window once `TANDEM_BENCH_MINIMIZE_SECS` seconds have passed,
/// when set. The energy benchmark minimizes Chromium browsers at the same point
/// over DevTools.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn minimize_from_env() {
    let Some(secs) = tandem_core::flags::BENCH_MINIMIZE_SECS
        .value()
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
