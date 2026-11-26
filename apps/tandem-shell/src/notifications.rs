//! Web notifications through the macOS notification center.
//!
//! `UNUserNotificationCenter` works only inside an app bundle, so outside one every
//! call here is skipped with a warning. macOS asks the human once, the first time a
//! site is allowed to show notifications.

// objc2 marks the class definition below `unsafe`.
#![allow(unsafe_code)]

use std::cell::{Cell, OnceCell};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use tandem_engine_cef::prompts::WebNotification;

define_class!(
    // SAFETY: NSObject may be subclassed. The delegate method matches the protocol.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// macOS hides notifications from the app in front. You are usually browsing
        /// when a site posts one, so show it anyway.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion_handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion_handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }
    }
);

thread_local! {
    static DELEGATE: OnceCell<Retained<Delegate>> = const { OnceCell::new() };
    static ASKED: Cell<bool> = const { Cell::new(false) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// The notification center, once this process is a bundled app with our delegate set.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    let mtm = MainThreadMarker::new()?;
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        tracing::warn!("not running from the app bundle. notifications are off");
        return None;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    DELEGATE.with(|d| {
        let delegate = d.get_or_init(|| {
            let this = Delegate::alloc(mtm).set_ivars(());
            // SAFETY: init is NSObject's designated initializer.
            unsafe { msg_send![super(this), init] }
        });
        center.setDelegate(Some(ProtocolObject::from_ref(&**delegate)));
    });
    Some(center)
}

/// Asks macOS to let tandem post notifications. Shows the system prompt at most once.
pub(crate) fn request_authorization() {
    if ASKED.with(|a| a.replace(true)) {
        return;
    }
    let Some(center) = center() else {
        return;
    };
    let done = RcBlock::new(|granted: Bool, error: *mut NSError| {
        if error.is_null() {
            tracing::info!(granted = granted.as_bool(), "notification authorization");
        } else {
            tracing::warn!("notification authorization failed");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
}

/// Posts a site's notification. The site's host is the subtitle, so you can tell
/// who sent it. A later notification with the same tag replaces the earlier one.
pub(crate) fn post(notification: &WebNotification) {
    request_authorization();
    let Some(center) = center() else {
        return;
    };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&notification.title));
    content.setSubtitle(&NSString::from_str(&notification.host));
    content.setBody(&NSString::from_str(&notification.body));
    content.setThreadIdentifier(&NSString::from_str(&notification.origin));
    let id = if notification.tag.is_empty() {
        let n = NEXT.with(|n| n.replace(n.get() + 1));
        format!("{}#{n}", notification.origin)
    } else {
        format!("{}#tag:{}", notification.origin, notification.tag)
    };
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&id),
        &content,
        None,
    );
    let done = RcBlock::new(|error: *mut NSError| {
        if !error.is_null() {
            tracing::warn!("could not post a notification");
        }
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
    tracing::info!(origin = %notification.origin, "notification posted");
}
