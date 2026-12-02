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
    /// Running an agent's JavaScript in the site's pages. Asked by tandem, never by
    /// the site. See ADR 0037.
    AgentScripts,
    /// Showing ads and trackers. Never asked: the human sets it from the tab menu
    /// or the command bar. `Allow` turns blocking off for the site, `Deny` turns it
    /// on whatever the global switch says. See ADR 0045.
    Ads,
}

impl SitePermission {
    /// Every permission a site can ask for, in prompt order. [`SitePermission::Ads`]
    /// is never asked, so it is not here.
    pub const ALL: [Self; 7] = [
        Self::Camera,
        Self::Microphone,
        Self::ScreenShare,
        Self::Location,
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
