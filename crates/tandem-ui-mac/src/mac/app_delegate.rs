//! The application delegate: URLs from other apps, the Settings menu item, and
//! turning off AppKit's window restoration.
//!
//! When tandem is the default browser, macOS sends links clicked elsewhere to
//! `application:openURLs:`. HTML files opened from Finder arrive the same way as
//! `file:` URLs. The Settings menu item sends `showSettings:` down the responder
//! chain, which ends here, and so do Check for updates, Restart to update and
//! Send feedback.
//!
//! It also tells the hang watcher whether tandem is in front, as the app becomes
//! active or not and its windows show or hide, so a hang says if it was felt. The
//! app hears of the first too, so a video can float as you leave.
//!
//! tandem restores its own session, so AppKit neither saves nor restores window
//! state. Its restoration ran at every launch before the first frame, and after a
//! crash it asked whether to reopen windows it could not reopen.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSApplicationOcclusionState, NSMenuItem,
};
use objc2_foundation::{NSArray, NSCoder, NSNotification, NSObject, NSURL};
use tandem_responsiveness::{Shown, recorder};

/// What the app does when macOS or the menu bar asks.
pub struct AppHooks {
    /// Open each URL another app handed over, in a quick window or a new tab.
    pub open_urls: Box<dyn Fn(Vec<String>)>,
    /// Show settings over the window used last.
    pub show_settings: Box<dyn Fn()>,
    /// Show the agents page over the window used last.
    pub show_agents: Box<dyn Fn()>,
    /// tandem came in front, or another app did.
    pub in_front: Box<dyn Fn(bool)>,
}

/// Instance variables of [`AppDelegate`].
struct AppDelegateIvars {
    hooks: AppHooks,
}

define_class!(
    // SAFETY: NSObject may be subclassed. Methods match the AppKit delegate and action
    // signatures, and the class is main thread only.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemAppDelegate"]
    #[ivars = AppDelegateIvars]
    struct AppDelegate;

    impl AppDelegate {
        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _sender: Option<&AnyObject>) {
            (self.ivars().hooks.show_settings)();
        }

        #[unsafe(method(showAgents:))]
        fn show_agents(&self, _sender: Option<&AnyObject>) {
            (self.ivars().hooks.show_agents)();
        }

        // AppKit asks for these by selector. They sit here, not in the
        // NSApplicationDelegate block, because the protocol on some macOS versions
        // does not declare them, and objc2 then panics at launch in debug builds.
        #[unsafe(method(application:shouldSaveSecureApplicationState:))]
        fn should_save_state(&self, _application: &NSApplication, _coder: &NSCoder) -> bool {
            false
        }

        #[unsafe(method(application:shouldRestoreSecureApplicationState:))]
        fn should_restore_state(&self, _application: &NSApplication, _coder: &NSCoder) -> bool {
            false
        }

        #[unsafe(method(checkForUpdates:))]
        fn check_for_updates(&self, _sender: Option<&AnyObject>) {
            super::updater::check_for_updates();
        }

        #[unsafe(method(sendFeedback:))]
        fn send_feedback(&self, _sender: Option<&AnyObject>) {
            super::feedback::show_feedback(self.mtm());
        }

        #[unsafe(method(restartToUpdate:))]
        fn restart_to_update(&self, _sender: Option<&AnyObject>) {
            super::updater::restart_to_update();
        }

        /// Hides Check for updates in builds that cannot update, such as dev builds.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> Bool {
            if item.action() == Some(sel!(checkForUpdates:)) {
                let available = super::updater::updates_available();
                item.setHidden(!available);
                return Bool::new(available);
            }
            Bool::YES
        }
    }

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidBecomeActive:))]
        fn did_become_active(&self, _notification: &NSNotification) {
            note_shown(self.mtm());
            note_front(self.mtm());
        }

        #[unsafe(method(applicationDidResignActive:))]
        fn did_resign_active(&self, _notification: &NSNotification) {
            note_shown(self.mtm());
            note_front(self.mtm());
        }

        #[unsafe(method(applicationDidChangeOcclusionState:))]
        fn did_change_occlusion_state(&self, _notification: &NSNotification) {
            note_shown(self.mtm());
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn supports_secure_restorable_state(&self, _application: &NSApplication) -> bool {
            true
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            let urls: Vec<String> = urls
                .iter()
                .filter_map(|url| url.absoluteString())
                .map(|s| s.to_string())
                .filter(|s| is_openable(s))
                .collect();
            tracing::info!(count = urls.len(), "opening urls from another app");
            if !urls.is_empty() {
                (self.ivars().hooks.open_urls)(urls);
            }
        }
    }
);

thread_local! {
    /// `NSApplication` holds its delegate weakly. This keeps ours alive.
    static DELEGATE: RefCell<Option<Retained<AppDelegate>>> = const { RefCell::new(None) };
}

/// Tells the hang watcher whether tandem is the active app with a window on screen.
fn note_shown(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    let visible = app
        .occlusionState()
        .contains(NSApplicationOcclusionState::Visible);
    recorder::set_shown(Shown::of(app.isActive(), visible));
}

/// Tells the app whether tandem is in front, on the next turn of the main queue:
/// AppKit may be inside a call the chrome made, and focus may bounce straight back.
fn note_front(mtm: MainThreadMarker) {
    super::main_queue::ticket(move |()| {
        let front = NSApplication::sharedApplication(mtm).isActive();
        if let Some(delegate) = DELEGATE.with(|d| d.borrow().clone()) {
            (delegate.ivars().hooks.in_front)(front);
        }
    })
    .complete(());
}

/// Schemes tandem opens when another app hands it a URL.
fn is_openable(url: &str) -> bool {
    ["http://", "https://", "file://"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

/// Makes tandem's delegate the app's delegate. Call once, on the main thread, as early
/// as possible: URLs that arrive before this are lost.
pub fn install_app_delegate(mtm: MainThreadMarker, hooks: AppHooks) {
    let app = NSApplication::sharedApplication(mtm);
    if let Some(previous) = app.delegate() {
        let previous: &AnyObject = previous.as_ref();
        tracing::warn!(class = %previous.class().name().to_string_lossy(), "replacing an existing app delegate");
    }
    let delegate = AppDelegate::alloc(mtm).set_ivars(AppDelegateIvars { hooks });
    // SAFETY: init is NSObject's designated initializer.
    let delegate: Retained<AppDelegate> = unsafe { msg_send![super(delegate), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.with(|d| *d.borrow_mut() = Some(delegate));
    note_shown(mtm);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_file_urls_open() {
        assert!(is_openable("https://example.com/"));
        assert!(is_openable("http://localhost:3000/"));
        assert!(is_openable("file:///Users/me/page.html"));
        assert!(!is_openable("javascript:alert(1)"));
        assert!(!is_openable("x-apple.systempreferences:"));
    }
}
