//! The trackpad tap a split makes as it snaps in. The only haptic in tandem.
//! See "Split view" in `docs/brand.md`.

use objc2_app_kit::{
    NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
    NSHapticFeedbackPerformer as _, NSWindow,
};

/// One light tap, for something that snapped into place in `window`. macOS plays
/// it on a trackpad that can, under a finger, if the human left haptics on.
/// Silent unless the human is in `window`, so a scripted run never taps.
pub(crate) fn snap(window: &NSWindow) {
    if window.isKeyWindow() {
        NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
            NSHapticFeedbackPattern::Alignment,
            NSHapticFeedbackPerformanceTime::Now,
        );
    }
}
