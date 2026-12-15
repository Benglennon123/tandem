//! The update Sparkle has downloaded and staged to install on quit.
//!
//! Sparkle tells its delegate once an update is staged, and hands over a block that
//! installs it now and relaunches. tandem keeps the block, marks the version ready in
//! [`crate::model::update`], and tells the app, which shows it in every window. The
//! human chooses when to restart, and confirms it first. Until then the update still installs on quit.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSObject, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer};

use crate::model::update;

/// What the app does once an update is ready, given its version.
type ReadyHook = Box<dyn Fn(&str)>;

thread_local! {
    /// Sparkle's block that installs the staged update now and relaunches.
    static INSTALL: RefCell<Option<RcBlock<dyn Fn()>>> = const { RefCell::new(None) };
    /// What the app does once an update is ready.
    static ON_READY: RefCell<Option<ReadyHook>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject may be subclassed. The method matches SPUUpdaterDelegate's
    // signature, and Sparkle calls its delegate on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemUpdaterDelegate"]
    pub(super) struct UpdaterDelegate;

    impl UpdaterDelegate {
        /// An update is staged to install on quit. Returning yes keeps Sparkle from
        /// reminding the human in a window of its own, since tandem says so itself.
        #[unsafe(method(updater:willInstallUpdateOnQuit:immediateInstallationBlock:))]
        fn will_install_on_quit(
            &self,
            _updater: &AnyObject,
            item: &AnyObject,
            install: &DynBlock<dyn Fn()>,
        ) -> Bool {
            staged(&item_version(item), install.copy());
            Bool::YES
        }

        /// An update is extracted, in every path: staged for quit, or about to
        /// install from Sparkle's own window. Starts warming it at once.
        #[unsafe(method(updater:didExtractUpdate:))]
        fn did_extract(&self, _updater: &AnyObject, _item: &AnyObject) {
            super::warm::warm_staged();
        }

        /// Sparkle is about to install and relaunch, from tandem's restart or its own
        /// window. Holds the install until the staged bundle is warm, so the relaunch
        /// does not wait on macOS's first check of it before `main`.
        #[unsafe(method(updater:shouldPostponeRelaunchForUpdate:untilInvokingBlock:))]
        fn postpone_relaunch(
            &self,
            _updater: &AnyObject,
            _item: &AnyObject,
            install: &DynBlock<dyn Fn()>,
        ) -> Bool {
            super::warm::after_warm(install.copy());
            Bool::YES
        }
    }

    unsafe impl NSObjectProtocol for UpdaterDelegate {}
);

impl UpdaterDelegate {
    /// A new delegate. Sparkle holds it weakly, so the updater keeps it.
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// Sets what the app does once an update is ready, given its version: show it in
/// every window and in settings.
pub fn on_update_ready(hook: impl Fn(&str) + 'static) {
    ON_READY.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
}

/// Asks first, then restarts tandem into the staged update, if there is one. It
/// runs on the next turn of the run loop, so a click or a menu item can call it from
/// inside its handler.
pub fn restart_to_update() {
    if INSTALL.with(|i| i.borrow().is_none()) {
        tracing::warn!("no update is ready to install");
        return;
    }
    let block = RcBlock::new(|_timer: NonNull<NSTimer>| {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let version = update::ready().unwrap_or_else(|| "a new version".to_owned());
        super::confirm::confirm_restart(mtm, &version, install_now);
    });
    // SAFETY: a one-shot timer on the main run loop, which this runs on.
    let timer =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, false, &block) };
    // SAFETY: a valid timer and the run loop's own constant.
    unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}

/// Runs Sparkle's block, which installs the staged update and relaunches.
fn install_now() {
    let install = INSTALL.with(|i| i.borrow().clone());
    if let Some(install) = install {
        tracing::info!(version = ?update::ready(), "restarting to update");
        install.call(());
    }
}

/// Keeps the install block, marks `version` ready and tells the app.
fn staged(version: &str, install: RcBlock<dyn Fn()>) {
    tracing::info!(version, "update ready to install");
    INSTALL.with(|i| *i.borrow_mut() = Some(install));
    update::set_ready(version);
    super::warm::warm_staged();
    ON_READY.with(|h| {
        if let Some(hook) = h.borrow().as_ref() {
            hook(version);
        }
    });
}

/// The version people see for an SUAppcastItem: its display version, or its build.
fn item_version(item: &AnyObject) -> String {
    // SAFETY: both are NSString properties on SUAppcastItem. The display version
    // falls back to the build in Sparkle itself, so the second is belt and braces.
    let shown: Option<Retained<NSString>> = unsafe { msg_send![item, displayVersionString] };
    let build: Option<Retained<NSString>> = unsafe { msg_send![item, versionString] };
    shown
        .or(build)
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "a new version".to_owned())
}
