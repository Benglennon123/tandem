//! Asks the human for Touch ID, an Apple Watch or the Mac's password. macOS draws the
//! prompt and decides.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAPolicy};

use crate::mac::main_queue::ticket;

/// How the human answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    /// It was them.
    Passed,
    /// They cancelled, or it did not match.
    Refused,
    /// This Mac has no password, so there is nothing to ask for.
    Unavailable,
}

/// Asks, then calls `done` on the main thread. The prompt reads "tandem is trying to"
/// and `reason`. Never passes by itself: each call makes its own context, which holds
/// no earlier answer.
pub(super) fn ask(reason: &str, done: impl FnOnce(Answer) + 'static) {
    // SAFETY: LAContext may be made on any thread.
    let context = unsafe { LAContext::new() };
    let policy = LAPolicy::DeviceOwnerAuthentication;
    // SAFETY: asks about a policy, with no prompt.
    if let Err(error) = unsafe { context.canEvaluatePolicy_error(policy) } {
        tracing::warn!(code = error.code(), "this Mac cannot ask who you are");
        done(Answer::Unavailable);
        return;
    }
    let ticket = std::sync::Mutex::new(Some(ticket(done)));
    let kept = context.clone();
    let block = RcBlock::new(move |passed: Bool, error: *mut NSError| {
        // The context must live until it answers.
        let _ = &kept;
        // SAFETY: the error is null or valid for this call.
        let code = unsafe { error.as_ref() }.map(NSError::code);
        tracing::info!(passed = passed.as_bool(), ?code, "asked who you are");
        if let Some(ticket) = ticket.lock().ok().and_then(|mut t| t.take()) {
            ticket.complete(if passed.as_bool() {
                Answer::Passed
            } else {
                Answer::Refused
            });
        }
    });
    // SAFETY: the reason is not empty, as the API requires. The block runs once, on a
    // queue of macOS's own, and hands its answer to the main thread.
    unsafe {
        context.evaluatePolicy_localizedReason_reply(policy, &NSString::from_str(reason), &block);
    }
}
