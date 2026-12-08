//! Times chrome actions from their input to the frame that shows them.
//!
//! Each window keeps a display link, paused unless an action waits for its frame.
//! When the chrome starts an action inside an input's handler, the link wakes, and
//! its next callback ends the action at the frame it targets. The matching is plain
//! data in [`crate::model::frame_timing`].
//!
//! `NSView`'s display link is new in macOS 14. On older systems actions are not
//! timed. Logs under `tandem::perf`: `what=action` at debug for each, and `slow
//! action` at info for any over 50 ms.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSView;
use objc2_foundation::{NSObject, NSProcessInfo, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;
use tandem_responsiveness::{ACTION_BUDGET, Action, micros, recorder};

use crate::model::frame_timing::{FrameTimer, Timed};

thread_local! {
    /// The target time of the last frame any window's link saw, in seconds
    /// since boot.
    static LAST_FRAME: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// The target time of the last timed frame, in seconds since boot. The instant
/// benchmark's driver reads it.
pub(crate) fn last_frame() -> f64 {
    LAST_FRAME.with(std::cell::Cell::get)
}

/// Instance variables of [`FrameTicker`].
struct TickerIvars {
    timer: Rc<RefCell<FrameTimer>>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. `tick:` takes the display link, as its
    // target's selector must, and the ivar is used on the main thread only.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemFrameTicker"]
    #[ivars = TickerIvars]
    struct FrameTicker;

    impl FrameTicker {
        #[unsafe(method(tick:))]
        fn tick(&self, link: &CADisplayLink) {
            let target = link.targetTimestamp();
            LAST_FRAME.with(|f| f.set(target));
            let done = self.ivars().timer.borrow_mut().frame(target);
            report(done);
            if !self.ivars().timer.borrow().is_waiting() {
                link.setPaused(true);
            }
        }
    }

    unsafe impl NSObjectProtocol for FrameTicker {}
);

impl FrameTicker {
    fn new(mtm: MainThreadMarker, timer: Rc<RefCell<FrameTimer>>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TickerIvars { timer });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// One window's action timing.
pub(crate) struct FrameWatch {
    timer: Rc<RefCell<FrameTimer>>,
    link: Option<Retained<CADisplayLink>>,
    /// False once making a link failed, so it is not tried again.
    supported: bool,
}

impl FrameWatch {
    /// A watch with no link yet. The link is made on the first action.
    pub(crate) fn new() -> Self {
        Self {
            timer: Rc::default(),
            link: None,
            supported: true,
        }
    }

    /// Starts timing `action` from the input being dispatched, if any, on the
    /// display that shows `view`. Actions with no input, such as an agent's, are
    /// not timed.
    pub(crate) fn begin(&mut self, view: &NSView, action: Action) {
        let Some(at) = recorder::input_at() else {
            return;
        };
        let Some(link) = self.link(view) else {
            return;
        };
        let now = NSProcessInfo::processInfo().systemUptime();
        let mut timer = self.timer.borrow_mut();
        let expired = timer.expire(now);
        timer.begin(action, at);
        drop(timer);
        report(expired);
        link.setPaused(false);
    }

    /// Stamps the next frame on the display that shows `view`, for the
    /// instant benchmark's driver, without timing an action.
    pub(crate) fn wake(&mut self, view: &NSView) {
        if let Some(link) = self.link(view) {
            link.setPaused(false);
        }
    }

    /// Whether an action already started from the input being dispatched.
    pub(crate) fn started_now(&self) -> bool {
        recorder::input_at().is_some_and(|at| self.timer.borrow().started_from(at))
    }

    fn link(&mut self, view: &NSView) -> Option<Retained<CADisplayLink>> {
        if self.link.is_none() && self.supported {
            self.link = make_link(view, Rc::clone(&self.timer));
            self.supported = self.link.is_some();
        }
        self.link.clone()
    }
}

impl Drop for FrameWatch {
    fn drop(&mut self) {
        // The link holds its target, so it must be invalidated to let both go.
        if let Some(link) = &self.link {
            link.invalidate();
        }
    }
}

/// A paused display link on `view`'s display, in the main run loop's common modes
/// so it ticks during menus and drags. None before macOS 14.
fn make_link(view: &NSView, timer: Rc<RefCell<FrameTimer>>) -> Option<Retained<CADisplayLink>> {
    let selector = sel!(displayLinkWithTarget:selector:);
    if !view.respondsToSelector(selector) {
        tracing::debug!(target: "tandem::perf", "no display link, so chrome actions are not timed");
        return None;
    }
    let ticker = FrameTicker::new(view.mtm(), timer);
    // SAFETY: the ticker answers `tick:` with the link as its one argument.
    let link = unsafe { view.displayLinkWithTarget_selector(&ticker, sel!(tick:)) };
    link.setPaused(true);
    // SAFETY: the main run loop, on the main thread, as `view` proves.
    unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
    Some(link)
}

fn report(done: Vec<Timed>) {
    for (action, took) in done {
        recorder::record_action(action, took);
        log(action, took);
    }
}

fn log(action: Action, took: Option<Duration>) {
    let action = action.name();
    match took {
        Some(took) if took > ACTION_BUDGET => tracing::info!(
            target: "tandem::perf",
            what = "action",
            action,
            to_frame_us = micros(took),
            "slow action"
        ),
        Some(took) => tracing::debug!(
            target: "tandem::perf",
            what = "action",
            action,
            to_frame_us = micros(took),
            "timed"
        ),
        None => tracing::debug!(target: "tandem::perf", what = "action", action, "no frame"),
    }
}
