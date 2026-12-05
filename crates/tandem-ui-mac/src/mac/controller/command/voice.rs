//! VoiceOver for the command bar. Focus stays in the input, so the bar says
//! which row is highlighted, as Spotlight does.

use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
    NSAccessibilityPostNotificationWithUserInfo,
};
use objc2_foundation::{NSDictionary, NSString};

use super::super::*;

/// Asks VoiceOver to say `words`, from `element`. Nothing happens while
/// VoiceOver is off.
pub(super) fn announce(element: &NSTextField, words: &str) {
    let words = NSString::from_str(words);
    let value: &AnyObject = &words;
    // SAFETY: the key is AppKit's announcement key, whose value is a string.
    let info = unsafe { NSDictionary::from_slices(&[NSAccessibilityAnnouncementKey], &[value]) };
    // SAFETY: the element is a live view, and the notification and its user
    // info are the ones AppKit documents for an announcement.
    unsafe {
        NSAccessibilityPostNotificationWithUserInfo(
            element,
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}
