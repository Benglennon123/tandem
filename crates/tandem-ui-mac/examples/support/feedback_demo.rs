//! The Send feedback window at each step, for pictures of it.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication};
use tandem_ui_mac::mac::FeedbackForm;
use tandem_ui_mac::model::feedback::Phase;

/// What the demo types.
const MESSAGE: &str = "Split view is lovely. I'd like to drag a tab out of a split \
     into its own window.";

/// The step a `--demo` name asks for.
pub(crate) fn phase(demo: &str) -> Option<Phase> {
    match demo {
        "feedback" => Some(Phase::Writing),
        "feedback-sending" => Some(Phase::Sending),
        "feedback-sent" => Some(Phase::Sent),
        "feedback-failed" => Some(Phase::Failed),
        "feedback-unavailable" => Some(Phase::Unavailable),
        _ => None,
    }
}

/// The form at `phase`, laid out but never shown.
#[allow(unsafe_code)]
pub(crate) fn form(
    mtm: MainThreadMarker,
    app: &NSApplication,
    phase: Phase,
    dark: Option<bool>,
) -> Rc<FeedbackForm> {
    // SAFETY: these are constants AppKit exports.
    let name = unsafe {
        if dark == Some(true) {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    app.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    // A dev build has no destination, so every step but the last is drawn as if
    // this one could send.
    let form = FeedbackForm::new(mtm, None);
    let (message, email) = match phase {
        Phase::Unavailable => ("", ""),
        _ => (MESSAGE, "you@example.com"),
    };
    form.show_demo(message, email, phase);
    form
}
