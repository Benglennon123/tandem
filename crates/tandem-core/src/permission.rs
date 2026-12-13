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
    /// Reaching apps on this device and devices on the local network, such as
    /// Okta Verify's sign-in check. Chrome calls it local network access.
    LocalNetwork,
    /// Showing notifications.
    Notifications,
    /// Reading the clipboard.
    Clipboard,
    /// Running an agent's JavaScript in the site's pages. Asked by tandem, never by
    /// the site.
    AgentScripts,
    /// Showing ads and trackers. Never asked: the human sets it from the tab menu
    /// or the command bar. `Allow` turns blocking off for the site, `Deny` turns it
    /// on whatever the global switch says.
    Ads,
}

impl SitePermission {
    /// Every permission a site can ask for, in prompt order. [`SitePermission::Ads`]
    /// is never asked, so it is not here.
    pub const ALL: [Self; 8] = [
        Self::Camera,
        Self::Microphone,
        Self::ScreenShare,
        Self::Location,
        Self::LocalNetwork,
        Self::Notifications,
        Self::Clipboard,
        Self::AgentScripts,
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
