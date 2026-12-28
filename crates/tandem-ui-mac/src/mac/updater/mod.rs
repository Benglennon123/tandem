//! Updates through Sparkle.
//!
//! The release bundle carries `Sparkle.framework` and an `Info.plist` with a feed URL
//! and the public key that signs updates. Dev builds have neither, so the updater
//! stays off and the menu item hides. Sparkle loads at run time, not at link time, so
//! the binary and its tests never need the framework.
//!
//! With automatic updates on, Sparkle checks every hour, downloads in the background
//! and installs when tandem quits. It never restarts the app on its own, so an agent
//! mid task is never cut off. Once an update is staged, [`ready`] says so in the
//! chrome, and the human can restart into it.

mod confirm;
mod ready;
mod warm;

use self::ready::UpdaterDelegate;
pub use self::ready::{on_update_ready, restart_to_update};
pub use self::warm::WARM_UP_ARG;

use std::cell::RefCell;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{MainThreadMarker, msg_send};
use objc2_foundation::{NSBundle, NSString};

use crate::model::update;

/// The Info.plist keys Sparkle needs before it can run.
const REQUIRED_KEYS: [&str; 2] = ["SUFeedURL", "SUPublicEDKey"];

/// Sparkle's controller, which owns the updater and its standard windows.
struct Sparkle {
    controller: Retained<AnyObject>,
    /// Sparkle holds its delegate weakly. This keeps it alive.
    _delegate: Retained<UpdaterDelegate>,
}

thread_local! {
    static UPDATER: RefCell<Option<Sparkle>> = const { RefCell::new(None) };
}

/// Starts the updater if this bundle ships one. `automatic` is the human's setting.
/// Call once, on the main thread, before the run loop gets busy.
pub fn start_updater(mtm: MainThreadMarker, automatic: bool) {
    match load(mtm) {
        Ok(sparkle) => {
            sparkle.set_automatic(automatic);
            // SAFETY: startUpdater is a no-argument method on SPUStandardUpdaterController.
            let () = unsafe { msg_send![&*sparkle.controller, startUpdater] };
            tracing::info!(automatic, version = %app_version(), "updater started");
            UPDATER.with(|u| *u.borrow_mut() = Some(sparkle));
        }
        Err(why) => tracing::info!(why, "updates are off in this build"),
    }
}

/// Whether this build can update itself.
#[must_use]
pub fn updates_available() -> bool {
    UPDATER.with(|u| u.borrow().is_some())
}

/// Checks for a new version now, with Sparkle's window showing the result. Once an
/// update is staged it offers the restart instead: Sparkle's session stays open until
/// the install, and it ignores a check while one is.
pub fn check_for_updates() {
    if update::ready().is_some() {
        restart_to_update();
        return;
    }
    UPDATER.with(|u| {
        if let Some(sparkle) = u.borrow().as_ref() {
            // SAFETY: checkForUpdates: is an action method taking an optional sender.
            let () =
                unsafe { msg_send![&*sparkle.controller, checkForUpdates: None::<&AnyObject>] };
        }
    });
}

/// Turns the daily check and background install on or off.
pub fn set_automatic_updates(on: bool) {
    UPDATER.with(|u| {
        if let Some(sparkle) = u.borrow().as_ref() {
            sparkle.set_automatic(on);
            tracing::info!(on, "automatic updates");
        }
    });
}

/// The version people see, from `CFBundleShortVersionString`.
#[must_use]
pub fn app_version() -> String {
    info_string("CFBundleShortVersionString").unwrap_or_else(|| "0.0.0".to_owned())
}

/// The bundle's build number, or `0` outside a bundle.
pub(crate) fn app_build() -> String {
    info_string("CFBundleVersion").unwrap_or_else(|| "0".to_owned())
}

impl Sparkle {
    fn set_automatic(&self, on: bool) {
        // SAFETY: updater returns the controller's SPUUpdater, which lives as long as it.
        let updater: Retained<AnyObject> = unsafe { msg_send![&*self.controller, updater] };
        // SAFETY: both are BOOL properties on SPUUpdater.
        unsafe {
            let () = msg_send![&*updater, setAutomaticallyChecksForUpdates: on];
            let () = msg_send![&*updater, setAutomaticallyDownloadsUpdates: on];
        }
    }
}

/// Loads Sparkle from the bundle's Frameworks folder and builds its controller,
/// not started yet. The error says why updates are off.
fn load(mtm: MainThreadMarker) -> Result<Sparkle, &'static str> {
    if REQUIRED_KEYS.iter().any(|key| info_string(key).is_none()) {
        return Err("no feed or signing key in Info.plist");
    }
    let main = NSBundle::mainBundle();
    let frameworks = main
        .privateFrameworksPath()
        .ok_or("the bundle has no Frameworks folder")?;
    let path = NSString::from_str(&format!("{frameworks}/Sparkle.framework"));
    let framework = NSBundle::bundleWithPath(&path).ok_or("Sparkle.framework is missing")?;
    // SAFETY: loading runs the framework's initializers. Sparkle ships signed inside
    // the bundle, and the bundle's seal covers it.
    if unsafe { framework.loadAndReturnError() }.is_err() {
        return Err("Sparkle.framework would not load");
    }
    let class = AnyClass::get(c"SPUStandardUpdaterController")
        .ok_or("Sparkle has no SPUStandardUpdaterController")?;
    let delegate = UpdaterDelegate::new(mtm);
    // SAFETY: the designated initializer of SPUStandardUpdaterController. The updater
    // delegate answers the one SPUUpdaterDelegate method it implements. The user
    // driver delegate is optional and nil here.
    let controller: Option<Retained<AnyObject>> = unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![
            alloc,
            initWithStartingUpdater: false,
            updaterDelegate: Some(&*delegate as &AnyObject),
            userDriverDelegate: None::<&AnyObject>
        ]
    };
    let controller = controller.ok_or("Sparkle would not start")?;
    Ok(Sparkle {
        controller,
        _delegate: delegate,
    })
}

/// A non-empty string from the main bundle's Info.plist.
fn info_string(key: &str) -> Option<String> {
    let value = NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(key))?;
    let value = value.downcast::<NSString>().ok()?.to_string();
    (!value.trim().is_empty()).then_some(value)
}
