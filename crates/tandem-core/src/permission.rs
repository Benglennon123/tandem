//! Site permissions: what a page may ask the human for, and the answer.

use serde::{Deserialize, Serialize};

/// A capability a site asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SitePermission {
    /// The camera.
    Camera,
    /// The microphone.
    Microphone,
    /// Capturing the screen, a window or a tab.
    ScreenShare,
    /// The device's location.
    Location,
    /// Showing notifications.
    Notifications,
    /// Reading the clipboard.
    Clipboard,
}

impl SitePermission {
    /// Every permission, in prompt order.
    pub const ALL: [Self; 6] = [
        Self::Camera,
        Self::Microphone,
        Self::ScreenShare,
        Self::Location,
        Self::Notifications,
        Self::Clipboard,
    ];
}

/// The human's answer for one site and permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// The site may use it.
    Allow,
    /// The site may not use it.
    Deny,
}
