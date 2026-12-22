//! Knowing when a window first reaches the screen.
//!
//! Ordering a window front only asks for it to show. AppKit draws it on a later
//! pass of the run loop. The window server reports that it is visible through the
//! window's occlusion state, which is the honest signal for launch timing.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::Message as _;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSWindow, NSWindowDidChangeOcclusionStateNotification, NSWindowOcclusionState,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};

/// One window waiting to be seen, and what to run when it is.
struct Waiting {
    window: Retained<NSWindow>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    then: Box<dyn FnOnce()>,
}

thread_local! {
    /// Windows not yet on screen. Only touched on the main thread.
    static WAITING: RefCell<Vec<Waiting>> = const { RefCell::new(Vec::new()) };
}

/// True while any part of `window` shows on a screen.
pub(super) fn visible(window: &NSWindow) -> bool {
    window
        .occlusionState()
        .contains(NSWindowOcclusionState::Visible)
}

/// Runs `then` once, the first time `window` is at least partly on screen. Runs it
/// now if the window already is. A window that never shows never runs it.
pub(crate) fn when_on_screen(window: &NSWindow, then: impl FnOnce() + 'static) {
    if visible(window) {
        then();
        return;
    }
    // The block captures nothing, so it is sendable. The main queue runs it on the
    // main thread, where the waiting list lives.
    let block = RcBlock::new(|_: NonNull<NSNotification>| fire_visible());
    let center = NSNotificationCenter::defaultCenter();
    let object: &AnyObject = window.as_ref();
    // SAFETY: the object is the window the notification names, the main queue runs
    // the block on the main thread, and the block captures nothing.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidChangeOcclusionStateNotification),
            Some(object),
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    };
    WAITING.with(|w| {
        w.borrow_mut().push(Waiting {
            window: window.retain(),
            observer,
            then: Box::new(then),
        });
    });
}

/// Runs the callback of every waiting window that is now on screen.
fn fire_visible() {
    let ready: Vec<Waiting> = WAITING.with(|w| {
        let mut waiting = w.borrow_mut();
        let (ready, still) = waiting.drain(..).partition(|w| visible(&w.window));
        *waiting = still;
        ready
    });
    let center = NSNotificationCenter::defaultCenter();
    for done in ready {
        let observer: &AnyObject = done.observer.as_ref();
        // SAFETY: the observer is the token `addObserverForName` returned.
        unsafe { center.removeObserver(observer) };
        (done.then)();
    }
}
