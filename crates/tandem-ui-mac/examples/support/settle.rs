//! Lets the run loop turn, so deferred work lands before a snapshot.

// Runs the main run loop for a while, so queued work and animations finish.
pub(super) fn settle(time: std::time::Duration) {
    use objc2_foundation::{NSDate, NSRunLoop};
    let until = NSDate::dateWithTimeIntervalSinceNow(time.as_secs_f64());
    NSRunLoop::currentRunLoop().runUntilDate(&until);
}
