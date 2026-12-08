//! Times when a seen frame reaches the screen, for the instant benchmark.
//!
//! A navigation started in the page, such as a link click, covers the tab with
//! a seen frame from a page event, outside any chrome action, so
//! [`super::frame_watch`] does not time it. Each such cover makes a one-shot
//! display link on its view, whose first callback stamps the frame that shows
//! it. The instant driver reads the last stamp. The veil owns the link and
//! ends it with itself, so it never outlives its view. None before macOS 14.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSView;
use objc2_foundation::{NSObject, NSProcessInfo, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;

thread_local! {
    /// The last cover: its uptime when made, and the target time of the frame
    /// that showed it, in seconds since boot, once known.
    static LAST: Cell<Option<(f64, Option<f64>)>> = const { Cell::new(None) };
}

/// The last cover: when it was made and the frame that showed it, in seconds
/// since boot.
pub(crate) fn last_cover() -> Option<(f64, Option<f64>)> {
    LAST.with(Cell::get)
}

define_class!(
    // SAFETY: NSObject may be subclassed. `tick:` takes the display link, as its
    // target's selector must. It runs on the main thread only.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemCoverTicker"]
    struct CoverTicker;

    impl CoverTicker {
        #[unsafe(method(tick:))]
        fn tick(&self, link: &CADisplayLink) {
            let target = link.targetTimestamp();
            tracing::debug!(target, "cover shown on screen");
            LAST.with(|last| {
                if let Some((made, None)) = last.get() {
                    last.set(Some((made, Some(target))));
                }
            });
            link.invalidate();
        }
    }

    unsafe impl NSObjectProtocol for CoverTicker {}
);

impl CoverTicker {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// A cover was just put on `view`. Stamps the frame that shows it, through the
/// link returned, which the caller invalidates once the cover goes.
pub(crate) fn covered(view: &NSView) -> Option<Retained<CADisplayLink>> {
    let now = NSProcessInfo::processInfo().systemUptime();
    LAST.with(|last| last.set(Some((now, None))));
    if !view.respondsToSelector(sel!(displayLinkWithTarget:selector:)) {
        tracing::debug!("cover not timed: no display link");
        return None;
    }
    tracing::debug!(in_window = view.window().is_some(), "cover timing");
    let ticker = CoverTicker::new(view.mtm());
    // SAFETY: the ticker answers `tick:` with the link as its one argument. The
    // link holds the ticker until it is invalidated on its first tick.
    let link = unsafe { view.displayLinkWithTarget_selector(&ticker, sel!(tick:)) };
    // SAFETY: the main run loop, on the main thread, as `view` proves.
    unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
    Some(link)
}
