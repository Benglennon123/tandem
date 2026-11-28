//! Turns a [`HitStep`] from the model into a `hitTest:` answer.

use objc2_app_kit::NSView;

use crate::model::pointer::HitStep;

/// The `hitTest:` answer for `view` that takes `step`. `default` runs NSView's
/// own `hitTest:` and is only called when the step needs it.
pub(crate) fn answer(
    view: &NSView,
    step: HitStep,
    default: impl FnOnce() -> *mut NSView,
) -> *mut NSView {
    let me = std::ptr::from_ref(view).cast_mut();
    match step {
        HitStep::Pass => std::ptr::null_mut(),
        HitStep::Take => me,
        HitStep::Default => default(),
        HitStep::TakeIfDefault => {
            if default().is_null() {
                std::ptr::null_mut()
            } else {
                me
            }
        }
    }
}
