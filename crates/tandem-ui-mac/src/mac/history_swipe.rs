//! Hears two-finger history swipes from tandem's CEF patch 0008, which posts
//! them as `TandemHistorySwipe` notifications with the page's view as the
//! object, when Chromium runs with `--tandem-history-swipe`. See
//! [`crate::model::ghost_history::swipe`].

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::NSView;
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSString};

use crate::model::ghost_history::swipe::{Phase, Swipe};

/// The notification the patch posts.
const NAME: &str = "TandemHistorySwipe";

/// Calls `heard` with the page's view and the swipe, on the main thread, for
/// every swipe report until the returned token drops.
#[must_use]
pub fn watch_history_swipes(heard: impl Fn(&NSView, Swipe) + 'static) -> SwipeWatch {
    let block = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: AppKit hands the block a valid notification for its call.
        let note = unsafe { note.as_ref() };
        let Some(view) = note.object().and_then(|o| o.downcast::<NSView>().ok()) else {
            return;
        };
        if let Some(swipe) = read(note) {
            heard(&view, swipe);
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str(NAME);
    // SAFETY: no queue, so the block runs where the patch posts, on the main
    // thread, as the swiper runs there. The observer is removed on drop.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block)
    };
    SwipeWatch { observer }
}

/// Reads a swipe from the notification's userInfo.
fn read(note: &NSNotification) -> Option<Swipe> {
    let info = note.userInfo()?;
    let value = |key: &str| info.objectForKey(&NSString::from_str(key));
    let phase = value("phase")?.downcast::<NSString>().ok()?;
    let forward = value("forward")?.downcast::<NSNumber>().ok()?;
    let progress = value("progress")?.downcast::<NSNumber>().ok()?;
    Some(Swipe {
        phase: Phase::parse(&phase.to_string())?,
        forward: forward.boolValue(),
        progress: progress.doubleValue(),
    })
}

/// Keeps a watch on swipes. Dropping it stops the watch.
#[derive(Debug)]
pub struct SwipeWatch {
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for SwipeWatch {
    fn drop(&mut self) {
        let observer: &AnyObject = self.observer.as_ref();
        // SAFETY: the observer is the token `addObserverForName` returned.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer) };
    }
}
