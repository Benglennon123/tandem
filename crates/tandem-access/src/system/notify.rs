//! Notifications, through the User Notifications framework. It works only inside
//! the app bundle.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_foundation::{NSBundle, NSError};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSettings, UNUserNotificationCenter,
};

use super::Reply;
use crate::State;

fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

/// Reads where notifications stand.
pub(super) fn check(reply: Reply) {
    let Some(center) = center() else {
        reply.send(State::Unavailable);
        return;
    };
    let handler = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the framework passes a valid settings object for the call.
        let status = unsafe { settings.as_ref() }.authorizationStatus();
        reply.send(match status {
            UNAuthorizationStatus::NotDetermined => State::NotAsked,
            UNAuthorizationStatus::Denied => State::Denied,
            _ => State::Allowed,
        });
    });
    center.getNotificationSettingsWithCompletionHandler(&handler);
}

/// Asks to post notifications.
pub(super) fn ask(reply: Reply) {
    let Some(center) = center() else {
        reply.send(State::Unavailable);
        return;
    };
    let handler = RcBlock::new(move |granted: Bool, error: *mut NSError| {
        if !error.is_null() {
            tracing::warn!("notification authorization failed");
        }
        reply.send(if granted.as_bool() {
            State::Allowed
        } else {
            State::Denied
        });
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &handler,
    );
}
