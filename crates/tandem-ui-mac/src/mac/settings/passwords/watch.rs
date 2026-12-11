//! Tells the page when to hide or lock: its window loses focus, or the Mac locks,
//! sleeps or switches to another user.

use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSWindowDidResignKeyNotification, NSWorkspace, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceSessionDidResignActiveNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName,
    NSString,
};

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Away {
    /// A window of tandem's lost the keyboard, to another app or another window.
    Focus,
    /// The Mac locked, slept or switched user.
    Mac,
}

/// What macOS posts when the screen locks. It has no constant.
const SCREEN_LOCKED: &str = "com.apple.screenIsLocked";

type Token = Retained<ProtocolObject<dyn NSObjectProtocol>>;

/// Watches until dropped. Main thread only.
pub(super) struct Watch {
    tokens: Vec<(Retained<NSNotificationCenter>, Token)>,
}

impl Watch {
    /// Calls `on_away` on the main thread, where each of these is posted.
    pub(super) fn new(on_away: impl Fn(Away) + 'static) -> Self {
        let on_away = Rc::new(on_away);
        let mut tokens = Vec::new();
        let mut add = |center: &Retained<NSNotificationCenter>, name: &NSNotificationName, away| {
            let on_away = Rc::clone(&on_away);
            let block = RcBlock::new(move |_: NonNull<NSNotification>| on_away(away));
            // SAFETY: no queue, so the block runs where the notification is posted,
            // which for these is the main thread. That is also where it was made.
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            };
            tokens.push((center.clone(), token));
        };
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        let lock: Retained<NSNotificationCenter> =
            Retained::into_super(NSDistributedNotificationCenter::defaultCenter());
        // SAFETY: reading immutable framework constants.
        unsafe {
            add(
                &NSNotificationCenter::defaultCenter(),
                NSWindowDidResignKeyNotification,
                Away::Focus,
            );
            for name in [
                NSWorkspaceSessionDidResignActiveNotification,
                NSWorkspaceScreensDidSleepNotification,
                NSWorkspaceWillSleepNotification,
            ] {
                add(&workspace, name, Away::Mac);
            }
        }
        add(&lock, &NSString::from_str(SCREEN_LOCKED), Away::Mac);
        Self { tokens }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        for (center, token) in &self.tokens {
            let token: &AnyObject = token.as_ref();
            // SAFETY: the observer is the token `addObserverForName` returned.
            unsafe { center.removeObserver(token) };
        }
    }
}
