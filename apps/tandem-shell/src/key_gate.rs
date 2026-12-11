//! Holds the launch while Chromium's key is out of reach, and tells the human.
//!
//! The engine looks the key up and decides. This shows its answer. See ADR 0073.

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use tandem_engine_cef::keychain::check::Check;
use tandem_engine_cef::keychain::gate::{self, Answer, Problem};
use tandem_ui_mac::mac::ask_key_notice;
use tandem_ui_mac::model::key_notice;

/// Whether Chromium may open the profile. Waits for the human when its key is out of
/// reach or gone. Call on the main thread, once `NSApp` exists.
pub(crate) fn may_start(check: Option<Check>) -> bool {
    let Some(mut check) = check else {
        return true;
    };
    gate::may_start(|| check.problem(), ask)
}

/// Tells the human about `problem` and returns their choice. A background launch has
/// nobody to ask, so it quits and leaves the profile as it is.
fn ask(problem: Problem) -> Answer {
    let Some(mtm) = MainThreadMarker::new().filter(|_| !crate::unattended::background()) else {
        return Answer::Quit;
    };
    let (notice, go_on) = match problem {
        Problem::Unreachable => (key_notice::unreachable(), Answer::TryAgain),
        Problem::Lost => (
            key_notice::lost(tandem_engine_cef::passwords::enabled()),
            Answer::CarryOn,
        ),
    };
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let answer = if ask_key_notice(mtm, &notice) {
        go_on
    } else {
        Answer::Quit
    };
    tracing::info!(?problem, ?answer, "told the human about chromium's key");
    answer
}
